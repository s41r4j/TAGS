//! Offline place names for GPS coordinates: the nearest of 34,000 towns and cities (GeoNames,
//! CC BY 4.0, assets/places.tsv). Nothing leaves the computer.
use std::{collections::HashMap, path::Path, sync::OnceLock};

pub struct Place {
    pub name: String,
    pub region: String,
    pub country: String,
    lat: f64,
    lon: f64,
    population: f64,
}
struct Index {
    places: Vec<Place>,
    /// 1°×1° cells -> places in them.
    grid: HashMap<(i32, i32), Vec<u32>>,
}
static INDEX: OnceLock<Option<Index>> = OnceLock::new();

/// Load the table once (about 2 MB). Call before `nearest`; later calls do nothing.
pub fn load(assets: &Path) {
    INDEX.get_or_init(|| {
        let text = std::fs::read_to_string(assets.join("places.tsv")).ok()?;
        let mut places = vec![];
        let mut grid: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
        for line in text.lines().filter(|l| !l.starts_with('#')) {
            let t: Vec<&str> = line.split('\t').collect();
            let (Some(lat), Some(lon)) = (t.get(3).and_then(|x| x.parse().ok()), t.get(4).and_then(|x| x.parse().ok())) else {
                continue;
            };
            grid.entry(cell(lat, lon)).or_default().push(places.len() as u32);
            let population = t.get(5).and_then(|x| x.parse().ok()).unwrap_or(15_000.);
            places.push(Place { name: t[0].into(), region: t[1].into(), country: t[2].into(), lat, lon, population });
        }
        Some(Index { places, grid })
    });
}
fn cell(lat: f64, lon: f64) -> (i32, i32) {
    (lat.floor() as i32, lon.floor() as i32)
}
/// Great-circle distance in kilometres.
pub fn km(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (la1, la2) = (a.0.to_radians(), b.0.to_radians());
    let dla = la2 - la1;
    let dlo = (b.1 - a.1).to_radians();
    let h = (dla / 2.).sin().powi(2) + la1.cos() * la2.cos() * (dlo / 2.).sin().powi(2);
    2. * 6371.0 * h.sqrt().asin()
}
/// The town or city a photo was taken in, within 60 km, if the table is loaded. Distance is
/// weighed against size (ln population − km/4), so a point in central Paris is "Paris", not the
/// district "Paris 01 Louvre", while a suburb 20 km from a big city keeps its own name.
pub fn nearest(lat: f64, lon: f64) -> Option<&'static Place> {
    let idx = INDEX.get()?.as_ref()?;
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) || (lat == 0. && lon == 0.) {
        return None;
    }
    let (cy, cx) = cell(lat, lon);
    let mut best: Option<(f64, &Place)> = None;
    for dy in -1..=1 {
        for dx in -1..=1 {
            // Wrap around the date line.
            let x = (cx + dx + 180).rem_euclid(360) - 180;
            for &i in idx.grid.get(&(cy + dy, x)).into_iter().flatten() {
                let p = &idx.places[i as usize];
                let d = km((lat, lon), (p.lat, p.lon));
                if d > 60. {
                    continue;
                }
                let score = p.population.max(1.).ln() - d / 4.;
                if best.is_none_or(|(b, _)| score > b) {
                    best = Some((score, p));
                }
            }
        }
    }
    best.map(|(_, p)| p)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_places_offline() {
        load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("assets"));
        let p = nearest(48.8606, 2.3376).expect("Paris"); // the Louvre
        assert_eq!((p.name.as_str(), p.country.as_str()), ("Paris", "France"));
        let p = nearest(19.076, 72.8777).expect("Mumbai");
        assert_eq!(p.region, "Maharashtra");
        assert_eq!(nearest(19.2183, 72.9781).unwrap().name, "Thāne"); // a suburb keeps its name (search ignores accents)
        assert!(nearest(0., -30.).is_none()); // mid-Atlantic
        assert!((km((51.5, 0.), (48.85, 2.35)) - 340.).abs() < 10.);
    }
}
