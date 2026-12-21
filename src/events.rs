use crate::db;
use anyhow::Result;
use rusqlite::{params, Connection};
#[derive(Clone)]
struct Row {
    h: String,
    t: i64,
    device: String,
    lat: Option<f64>,
    lon: Option<f64>,
    old: Option<i64>,
    weak: bool,
}
fn geo(a: &Row, b: &Row) -> Option<f64> {
    let (la, lo, lb, lp) = (a.lat?, a.lon?, b.lat?, b.lon?);
    let dlat = (la - lb).to_radians();
    let dlon = (lo - lp).to_radians();
    let x = (dlat / 2.).sin().powi(2)
        + la.to_radians().cos() * lb.to_radians().cos() * (dlon / 2.).sin().powi(2);
    Some(6371. * 2. * x.clamp(0., 1.).sqrt().asin())
}
fn near(a: &Row, b: &Row, gap: i64) -> bool {
    let dt = b.t - a.t;
    if dt < 0 || dt > gap {
        return false;
    }
    if geo(a, b).is_some_and(|d| d > 15.) {
        return false;
    }
    if a.weak || b.weak {
        return dt <= 300 && !a.device.is_empty() && a.device == b.device;
    }
    if !a.device.is_empty() && !b.device.is_empty() && a.device != b.device {
        return geo(a, b).is_some_and(|d| d < 0.5) && dt <= 900;
    }
    true
}
pub fn correlate(c: &Connection, gap_minutes: i64) -> Result<()> {
    let tx = rusqlite::Transaction::new_unchecked(c, rusqlite::TransactionBehavior::Immediate)?;
    let mut s=tx.prepare("SELECT hash,capture_ts,device,lat,lon,event_id,date_source FROM assets WHERE capture_ts>0 AND EXISTS(SELECT 1 FROM locations WHERE hash=assets.hash AND present=1) ORDER BY capture_ts")?;
    let rows = s
        .query_map([], |r| {
            Ok(Row {
                h: r.get(0)?,
                t: r.get(1)?,
                device: r.get(2)?,
                lat: r.get(3)?,
                lon: r.get(4)?,
                old: r.get(5)?,
                weak: r.get::<_, String>(6)?.contains("fallback"),
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(s);
    tx.execute("DELETE FROM event_dirty", [])?;
    let mut used = std::collections::HashSet::new();
    let mut i = 0;
    while i < rows.len() {
        let mut j = i + 1;
        while j < rows.len()
            && rows[j].t - rows[i].t <= 8 * 3600
            && near(&rows[j - 1], &rows[j], gap_minutes.clamp(5, 180) * 60)
        {
            j += 1;
        }
        let chunk = &rows[i..j];
        if chunk.len() >= 2 {
            let id = if let Some(id) = chunk
                .iter()
                .filter_map(|r| r.old)
                .find(|id| !used.contains(id))
            {
                id
            } else {
                tx.execute("INSERT INTO events(start,end,device,confidence,lat,lon) VALUES (?1,?2,?3,?4,?5,?6)",params![chunk[0].t,chunk.last().unwrap().t,chunk[0].device,0.5,chunk[0].lat,chunk[0].lon])?;
                tx.last_insert_rowid()
            };
            used.insert(id);
            let conf = if chunk.iter().all(|r| !r.weak) && chunk.iter().any(|r| r.lat.is_some()) {
                0.85
            } else if chunk.iter().all(|r| !r.weak) {
                0.65
            } else {
                0.35
            };
            tx.execute(
                "UPDATE events SET start=?1,end=?2,confidence=?3 WHERE id=?4",
                params![chunk[0].t, chunk.last().unwrap().t, conf, id],
            )?;
            for r in chunk {
                if r.old != Some(id) {
                    tx.execute(
                        "DELETE FROM tags WHERE hash=?1 AND source='event-inferred'",
                        [&r.h],
                    )?;
                    tx.execute(
                        "UPDATE assets SET event_id=?1 WHERE hash=?2",
                        params![id, r.h],
                    )?;
                    db::refresh(&tx, &r.h)?;
                }
            }
            let mut labels=tx.prepare("SELECT t.name,count(DISTINCT t.hash) n FROM tags t JOIN assets a ON a.hash=t.hash WHERE a.event_id=?1 AND a.copies>0 AND t.source='ai' AND t.name IN ('wedding','wedding ceremony','birthday party','Christmas celebration','Diwali celebration','festival','graduation','concert','sports event','family gathering') GROUP BY t.name ORDER BY n DESC LIMIT 1")?;
            use rusqlite::OptionalExtension;
            let label: Option<(String, i64)> = labels
                .query_row([id], |r| Ok((r.get(0)?, r.get(1)?)))
                .optional()?;
            drop(labels);
            let expected = label.filter(|(_, n)| *n >= 2)
                .map(|(label, _)| format!("{} {}", label, crate::media::date_string(chunk[0].t)));
            for r in chunk {
                let removed = tx.prepare_cached("DELETE FROM tags WHERE hash=?1 AND source='event-inferred' AND name IS NOT ?2")?
                    .execute(params![r.h, expected])?;
                let added = if let Some(label) = &expected {
                    tx.prepare_cached("INSERT INTO tags(hash,name,source,confidence) SELECT ?1,?2,'event-inferred',?3 WHERE NOT EXISTS(SELECT 1 FROM rejected_tags WHERE hash=?1 AND name=?2)
                        ON CONFLICT(hash,name,source) DO UPDATE SET confidence=excluded.confidence WHERE confidence!=excluded.confidence")?
                        .execute(params![r.h, label, conf])?
                } else { 0 };
                if removed + added > 0 {
                    db::refresh(&tx, &r.h)?;
                }
            }
        } else if let Some(old) = chunk[0].old {
            let name: String = tx
                .query_row("SELECT name FROM events WHERE id=?1", [old], |r| r.get(0))
                .unwrap_or_default();
            let removed = tx.execute("DELETE FROM tags WHERE hash=?1 AND source='event-inferred'", [&chunk[0].h])?;
            if name.is_empty() {
                tx.execute(
                    "UPDATE assets SET event_id=NULL WHERE hash=?1",
                    [&chunk[0].h],
                )?;
            }
            if removed > 0 || name.is_empty() {
                db::refresh(&tx, &chunk[0].h)?;
            }
        }
        i = j;
    }
    db::refresh_event_summaries(&tx)?;
    tx.commit()?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn r(t: i64, weak: bool) -> Row {
        Row {
            h: "".into(),
            t,
            device: "camera".into(),
            lat: None,
            lon: None,
            old: None,
            weak,
        }
    }
    #[test]
    fn weak_dates() {
        assert!(near(&r(0, true), &r(100, true), 2700));
        assert!(!near(&r(0, true), &r(400, true), 2700));
        assert!(near(&r(0, false), &r(400, false), 2700));
    }
}
