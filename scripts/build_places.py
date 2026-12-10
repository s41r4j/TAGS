"""Build assets/places.tsv (offline place names) from GeoNames, CC BY 4.0.

Download from https://download.geonames.org/export/dump/ into one folder:
cities15000.zip (unzipped into <folder>/x/), countryInfo.txt and admin1CodesASCII.txt. Then:

    python3 scripts/build_places.py <folder> assets/places.tsv
"""
import sys, csv
geo, out = sys.argv[1], sys.argv[2]
countries = {}
for l in open(geo + "/countryInfo.txt", encoding="utf8"):
    if l.startswith("#"): continue
    t = l.rstrip("\n").split("\t"); countries[t[0]] = t[4]
admin = {}
for l in open(geo + "/admin1CodesASCII.txt", encoding="utf8"):
    t = l.rstrip("\n").split("\t"); admin[t[0]] = t[1]
n = 0
with open(out, "w", encoding="utf8") as o:
    o.write("# Cities with 15,000+ people, from GeoNames (geonames.org), CC BY 4.0.\n# name\tregion\tcountry\tlat\tlon\tpopulation\n")
    for l in open(geo + "/x/cities15000.txt", encoding="utf8"):
        t = l.rstrip("\n").split("\t")
        if t[7] in ("PPLX", "PPLH", "PPLQ", "PPLW"): continue  # districts, historical, abandoned, destroyed
        name, lat, lon, cc, a1, pop = t[1], float(t[4]), float(t[5]), t[8], t[10], int(t[14] or 0)
        clean = lambda s: s.replace("\t", " ").strip()
        o.write(f"{clean(name)}\t{clean(admin.get(cc + '.' + a1, ''))}\t{clean(countries.get(cc, cc))}\t{lat:.4f}\t{lon:.4f}\t{pop}\n"); n += 1
print(n, "places")
