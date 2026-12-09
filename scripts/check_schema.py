#!/usr/bin/env python3
"""Test the actual SQL statements extracted from Rust using Python SQLite."""
import pathlib,re,sqlite3
ROOT=pathlib.Path(__file__).resolve().parents[1];source=(ROOT/'src/db.rs').read_text();schema=re.search(r'c\.execute_batch\(r#"(.*?)"#\)',source,re.S).group(1)
con=sqlite3.connect(':memory:');con.executescript(schema);con.execute("INSERT INTO assets(hash,kind,size,width,height,duration,codec,capture_ts,date_source,device,colors,color,phash,frame_hashes,frame_times,fingerprint,warning) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",('a'*64,'image',2048,1920,1080,0.,'','1760000000','exif','camera','red','red','0','[]','[]','f',''))
con.execute("INSERT INTO locations(path,hash,size,mtime_ns,root,seen,present) VALUES(?,?,?,?,?,?,?)",('/photos/test.jpg','a'*64,2048,1,'/photos',1,1));con.execute("INSERT INTO tags(hash,name,source) VALUES(?,?,?)",('a'*64,'wedding','user'))
refresh=re.search(r'c\.execute\(r#"(INSERT INTO search_index.*?)"#',source,re.S).group(1);con.execute(refresh,('a'*64,));assert con.execute("SELECT hash FROM search_index WHERE search_index MATCH 'wedding'").fetchone()[0]=='a'*64
search=re.search(r'let sql\s*=\s*format!\(\s*r#"(SELECT a.hash.*?)"#',source,re.S).group(1).replace('{order}','a.capture_ts DESC')
params=['','', '', '', '', '',0,0,0,0,0,0,'','',0,0,'',0,0,80,0]
assert len(con.execute(search,params).fetchall())==1
params[0]='"wedding"*';assert len(con.execute(search,params).fetchall())==1
params[0]='"mountain"*';assert len(con.execute(search,params).fetchall())==0
params[0]='';params[7]=1024;assert len(con.execute(search,params).fetchall())==0
stats=re.search(r'r#"(WITH live AS.*?)"#',source,re.S).group(1);row=con.execute(stats).fetchone();assert row[0]==1 and row[8]==1 and row[11]==2048,row
con.execute("INSERT INTO assets(hash,kind,size) VALUES(?,?,?)",('b'*64,'image',10));row=con.execute(stats).fetchone();assert row[0]==1,'orphaned asset without a present file must not be counted'
top=re.search(r'fn top_tags.*?r#"(.*?)"#',source,re.S).group(1);assert con.execute(top).fetchall()==[('wedding',1,1)]
for kind in ('people','events'):
    con.execute(re.search(r'"%s" => \{\s*r#"(.*?)"#'%kind,source,re.S).group(1)).fetchall()
print('PASS: schema, FTS refresh, tag search, size filter, live stats, top tags, people and events lists')
