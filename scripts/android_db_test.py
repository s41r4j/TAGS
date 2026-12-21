"""Exercise the Android schema and upgrade SQL on host SQLite with FTS4."""
from pathlib import Path
import re
import sqlite3
import unittest

ROOT = Path(__file__).resolve().parents[1]
SOURCE = (ROOT / "android/app/src/main/java/app/tags/data/Db.kt").read_text()


def sql(name):
    return re.search(rf'val {name} = ("""|")(.*?)\1', SOURCE, re.S)[2]


def schema():
    return (sql("SCHEMA").replace("$VISIBLE", sql("VISIBLE")).replace("$OCR_QUEUE", sql("OCR_QUEUE"))
            .replace("$FRAMES", sql("FRAMES")).replace("$HIDDEN", sql("HIDDEN")))


class AndroidIndex(unittest.TestCase):
    def setUp(self):
        self.db = sqlite3.connect(":memory:")
        self.addCleanup(self.db.close)
        self.db.executescript(schema())

    def rows(self, query):
        return self.db.execute(query).fetchall()

    def test_visibility_and_restoration(self):
        self.db.executescript("""
            INSERT INTO items(uri,video) VALUES ('picked',0),('private',1);
            INSERT INTO tags(item,name,source) VALUES(2,'family','user');
            INSERT INTO people(name) VALUES ('Pat');
            INSERT INTO faces(item,person,emb) VALUES(2,1,x'01');
        """)
        update = re.search(r'UPDATE items SET seen=\? WHERE id IN ', SOURCE)[0] + "(?)"
        people = re.search(r'"""(SELECT p.id, p.name, count.*?)"""', SOURCE, re.S)[1].replace('$filter', '')
        tags = re.search(r'"""(SELECT t.name, count.*?max\(t.item\).*?)"""', SOURCE, re.S)[1].replace('$limit', '8')
        for seen in (-1, 0):
            self.db.execute(update, (seen, 2))
            self.assertEqual(len(self.rows("SELECT * FROM visible_items")), 1 if seen else 2)
            self.assertEqual(self.rows(people), [] if seen else [(1, 'Pat', 1, 1)])
            self.assertEqual(self.db.execute(tags, ('fam%', '% fam%', 'fam')).fetchall(),
                             [] if seen else [('family', 1, 2)])

    def test_large_ocr_queue_uses_index_and_skips_unavailable_media(self):
        self.db.executemany("INSERT INTO items(uri,video,ai,taken,ocr_v) VALUES(?,0,1,?,?)",
                            ((str(i), i, int(i % 5 != 0)) for i in range(6000)))
        self.db.executescript("UPDATE items SET seen=-1 WHERE taken=5995; UPDATE items SET video=1 WHERE taken=5990;")
        query = "SELECT taken FROM visible_items WHERE video=0 AND ai!=0 AND ocr_v=0 ORDER BY taken DESC,id DESC LIMIT 12"
        plan = self.rows("EXPLAIN QUERY PLAN " + query)
        self.assertTrue(any("items_ocr" in r[-1] for r in plan), plan)
        self.assertEqual(self.rows(query), [(5985 - 5*i,) for i in range(12)])
        self.db.execute("DROP INDEX items_ocr")
        self.db.execute(sql("OCR_QUEUE"))
        self.assertEqual(self.rows(query)[0], (5985,))

    def test_reset_and_id_reuse(self):
        self.db.executescript("""
            INSERT INTO items(uri,video) VALUES ('old',0);
            INSERT INTO hidden VALUES(1,1,'flagged',1);
            INSERT INTO searches VALUES('private',0);
        """)
        tables = SOURCE.split("fun reset()")[1].split("d.execSQL")[0]
        for table in re.findall(r'"(\w+)"', tables):
            self.db.execute("DELETE FROM " + table)
        self.db.execute("INSERT INTO items(uri,video) VALUES ('new',0)")
        self.assertEqual(self.rows("SELECT id FROM items"), [(1,)])
        self.assertEqual(self.rows("SELECT * FROM hidden"), [])
        self.assertEqual(self.rows("SELECT * FROM searches"), [])

    def test_upgrade_and_deferred_retries(self):
        self.db.executescript("""
            DROP VIEW visible_items;
            ALTER TABLE items DROP COLUMN retry_at;
            ALTER TABLE items DROP COLUMN volume;
            INSERT INTO items(uri,video,ai,ocr_v) VALUES ('a',0,2,1),('b',0,1,1);
            INSERT INTO ocr VALUES(1,''),(2,'receipt');
            INSERT INTO hidden VALUES(1,1,'stale',1);
        """)
        migration = SOURCE.split('if (oldVersion < 4) {')[1].split('}')[0]
        for statement in re.findall(r'db.execSQL\((.*?)\)\n', migration):
            self.db.execute(sql('VISIBLE') if statement == 'VISIBLE' else statement.strip('"'))
        self.db.execute(re.search(r'if \(oldVersion < 6\) db.execSQL\("(.*?)"\)', SOURCE)[1])
        self.assertEqual(self.rows("SELECT DISTINCT volume FROM visible_items"), [("",)])
        self.assertEqual(self.rows("SELECT * FROM hidden"), [])
        self.assertEqual(self.rows("SELECT ocr_v FROM visible_items ORDER BY id"), [(0,), (1,)])
        self.db.execute("UPDATE items SET ocr_v=-1,retry_at=100 WHERE id=2")
        retry = SOURCE.split("fun retryDue()")[1].split("fun fail(")[0]
        query = ''.join(re.findall(r'"([^"]+)"', retry)).replace('$FAILED', '2').replace('$PENDING', '0')
        self.db.execute(query, (99,))
        self.assertEqual(self.rows("SELECT ai,ocr_v FROM items ORDER BY id"), [(0, 0), (1, -1)])
        self.db.execute(query, (100,))
        self.assertEqual(self.rows("SELECT ai,ocr_v FROM items ORDER BY id"), [(0, 0), (1, 0)])


if __name__ == "__main__":
    unittest.main()
