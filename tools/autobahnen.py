#!/usr/bin/env python3
"""Works out `data/autobahnen.ron` from real maps: python3 tools/autobahnen.py CACHE

Every autobahn below is looked for in OpenStreetMap's motorways, and what the
game wants to know is measured along it: which cities it passes and at which
kilometre, how high the land is, where there are limits, bridges, tunnels,
junctions and speed cameras. What is fetched is kept in the folder CACHE.

(c) OpenStreetMap contributors, ODbL. Heights: EU-DEM (Copernicus), by
opentopodata.org. The border: Natural Earth, public domain.
"""
import heapq, json, math, os, re, sys, time, urllib.parse, urllib.request
from collections import Counter, defaultdict

SCALE = 5.0  # One kilometre in the game stands for five.
CACHE = sys.argv[1]
AREA = 'area["ISO3166-1"="DE"][admin_level=2]->.d;'
JUMP = 'jump'

# key, name, the roads it runs on, where it leads through (a jump where a gap
# in the network is crossed), names of its ends, what the signs say beyond.
WAYS = [
    ('a1', 'A1', 'A1 A48', [(10.95, 54.35), (8.9, 53.02), (7.1, 51.38), (6.66, 50.43), JUMP, (6.86, 50.23), (6.98, 49.26)], ('HEILIGENHAFEN', 'SAARBRÜCKEN'), ('PUTTGARDEN', 'METZ'), ('OSTSEE', 'FRANCE')),
    ('a2', 'A2', 'A40 A3 A2 A10 A12', [(6.21, 51.41), (6.77, 51.45), (9.8, 52.42), (11.65, 52.2), (13.2, 52.31), (14.58, 52.31)], ('STRAELEN', 'FRANKFURT (ODER)'), ('VENLO', 'POZNAN'), ('NEDERLAND', 'POLSKA')),
    ('a3', 'A3', 'A3', [(6.10, 51.87), (7.0, 50.93), (8.6, 50.03), (11.1, 49.4), (13.42, 48.43)], ('ELTEN', 'SUBEN'), ('ARNHEM', 'LINZ'), ('NEDERLAND', 'ÖSTERREICH')),
    ('a4', 'A4', 'A4 A45 A5 A7 A480', [(6.03, 50.85), (7.0, 50.88), (7.85, 51.0), (8.7, 50.54), (9.5, 50.84), (11.0, 50.93), (13.65, 51.1), (15.02, 51.18)], ('AACHEN', 'GÖRLITZ'), ('MAASTRICHT', 'WROCLAW'), ('NEDERLAND', 'POLSKA')),
    ('a5', 'A5', 'A7 A5', [(9.53, 51.28), (9.52, 50.80), (8.6, 50.1), (8.42, 48.95), (7.60, 47.59)], ('KASSEL', 'WEIL AM RHEIN'), ('GÖTTINGEN', 'BASEL'), ('', 'SCHWEIZ')),
    ('a6', 'A6', 'A6 A61', [(6.97, 49.19), (8.3, 49.55), (9.2, 49.2), (11.05, 49.38), (12.52, 49.64)], ('SAARBRÜCKEN', 'WAIDHAUS'), ('METZ', 'PLZEN'), ('FRANCE', 'CESKO')),
    ('a7', 'A7', 'A7', [(9.35, 54.80), (9.8, 52.4), (9.95, 49.75), (10.67, 47.57)], ('FLENSBURG', 'FÜSSEN'), ('KOLDING', 'REUTTE'), ('DANMARK', 'ÖSTERREICH')),
    ('a8', 'A8', 'A8 A620 A65 A5 A99', [(6.38, 49.48), (6.9, 49.35), (7.55, 49.22), JUMP, (8.12, 49.2), (8.28, 49.03), JUMP, (8.46, 48.96), (9.98, 48.45), (11.45, 48.16), (12.97, 47.77)], ('PERL', 'BAD REICHENHALL'), ('LUXEMBOURG', 'SALZBURG'), ('LUXEMBOURG', 'ÖSTERREICH')),
    ('a9', 'A9', 'A11 A10 A9 A99 A8 A93', [(14.40, 53.32), (12.9, 52.28), (11.9, 50.3), (11.62, 48.3), (12.19, 47.62)], ('POMELLEN', 'KIEFERSFELDEN'), ('SZCZECIN', 'KUFSTEIN'), ('POLSKA', 'ÖSTERREICH')),
    ('a20', 'A20', 'A20 A11', [(10.32, 53.92), (12.1, 54.03), (13.9, 53.35), (14.40, 53.32)], ('BAD SEGEBERG', 'POMELLEN'), ('HAMBURG', 'SZCZECIN'), ('', 'POLSKA')),
    ('a24', 'A24', 'A24 A10 A13 A4 A17', [(10.12, 53.55), (12.8, 52.9), (13.6, 52.3), (13.7, 51.13), (13.93, 50.78)], ('HAMBURG', 'BREITENAU'), ('BREMEN', 'PRAHA'), ('', 'CESKO')),
    ('a27', 'A27', 'A27 A7', [(8.70, 53.83), (8.9, 53.1), (9.58, 52.8), (9.85, 52.42)], ('CUXHAVEN', 'HANNOVER'), ('HELGOLAND', 'KASSEL'), ('NORDSEE', '')),
    ('a31', 'A31', 'A31', [(7.22, 53.36), (7.3, 52.3), (6.97, 51.56)], ('EMDEN', 'BOTTROP'), ('BORKUM', 'ESSEN'), ('NORDSEE', '')),
    ('a45', 'A45', 'A45', [(7.42, 51.53), (8.6, 50.55), (8.98, 50.04)], ('DORTMUND', 'ASCHAFFENBURG'), ('MÜNSTER', 'WÜRZBURG'), ('', '')),
    ('a61', 'A61', 'A61', [(6.18, 51.33), (7.5, 50.35), (8.30, 49.5), (8.52, 49.31)], ('KALDENKIRCHEN', 'HOCKENHEIM'), ('VENLO', 'STUTTGART'), ('NEDERLAND', '')),
    ('a96', 'A96', 'A96', [(11.47, 48.13), (10.2, 47.98), (9.73, 47.57)], ('MÜNCHEN', 'LINDAU'), ('SALZBURG', 'BREGENZ'), ('', 'ÖSTERREICH')),
]

# The country's regions by a few places in each, and how much the road there
# winds, climbs, and goes along with the wide swells of the land.
REGIONS = {
    'SCHLESWIG-HOLSTEIN': ((.60, .30, .20), [(9.4, 54.7), (9.6, 54.3), (9.95, 54.0), (10.3, 53.85)]),
    'OSTSEE': ((.60, .35, .15), [(10.9, 54.3), (10.75, 54.05), (11.4, 53.9), (12.1, 54.0), (13.1, 54.1)]),
    'MECKLENBURG': ((.70, .40, .30), [(11.2, 53.45), (12.0, 53.3), (13.2, 53.65)]),
    'UCKERMARK': ((.70, .45, .30), [(13.9, 53.3), (13.8, 53.0)]),
    'MARK BRANDENBURG': ((.50, .15, .12), [(12.6, 52.95), (12.5, 52.3), (14.2, 52.33), (12.7, 52.05), (13.1, 52.9)]),
    'SPREEWALD': ((.50, .12, .10), [(13.8, 51.95), (13.8, 51.6)]),
    'LAUSITZ': ((.80, .55, .50), [(14.4, 51.2), (14.9, 51.2), (13.9, 51.3)]),
    'OSTFRIESLAND': ((.45, .08, .05), [(7.3, 53.3), (7.5, 53.0), (8.6, 53.7), (8.65, 53.4)]),
    'EMSLAND': ((.45, .12, .08), [(7.2, 52.7), (7.2, 52.4), (8.2, 52.7)]),
    'LÜNEBURGER HEIDE': ((.60, .35, .25), [(9.9, 53.2), (9.8, 52.9), (9.4, 52.95), (9.3, 53.25)]),
    'HANNOVERSCHE BÖRDE': ((.45, .15, .15), [(9.8, 52.35), (10.3, 52.3), (10.8, 52.3)]),
    'MAGDEBURGER BÖRDE': ((.45, .18, .15), [(11.2, 52.2), (11.7, 52.2), (12.1, 51.75)]),
    'WESERBERGLAND': ((.85, .75, .70), [(9.0, 52.2), (8.7, 52.05), (9.3, 52.3)]),
    'LEINEBERGLAND': ((.85, .75, .80), [(10.05, 52.0), (9.95, 51.6)]),
    'KASSELER BERGE': ((1.15, 1.10, 1.30), [(9.6, 51.35), (9.5, 51.1)]),
    'RHÖN': ((1.05, 1.10, 1.30), [(9.6, 50.6), (9.8, 50.3)]),
    'HESSISCHES BERGLAND': ((1.0, 1.0, 1.1), [(9.4, 50.8), (9.0, 50.65), (9.8, 50.92)]),
    'THÜRINGEN': ((.80, .65, .60), [(10.4, 50.95), (11.0, 50.93), (11.6, 50.9), (11.9, 51.1)]),
    'VOGTLAND': ((.95, .90, .90), [(11.8, 50.5), (11.9, 50.3), (12.2, 50.87)]),
    'ERZGEBIRGE': ((.90, .85, .85), [(12.8, 50.85), (13.2, 50.98), (13.92, 50.82)]),
    'MÜNSTERLAND': ((.50, .15, .12), [(7.6, 52.0), (7.9, 51.7), (6.95, 51.95), (7.8, 52.2)]),
    'NIEDERRHEIN': ((.45, .10, .08), [(6.3, 51.75), (6.3, 51.4), (6.5, 51.2), (6.6, 51.65), (6.3, 50.9)]),
    'BERGISCHES LAND': ((.95, .95, .95), [(7.2, 51.25), (7.3, 50.98)]),
    'SAUERLAND': ((1.1, 1.15, 1.40), [(7.6, 51.25), (7.8, 51.05), (8.1, 50.85)]),
    'EIFEL': ((1.0, 1.0, 1.2), [(6.7, 50.45), (6.9, 50.2), (6.85, 49.95), (7.1, 50.5)]),
    'WESTERWALD': ((.95, .90, .95), [(7.6, 50.55), (7.9, 50.45), (8.3, 50.7)]),
    'TAUNUS': ((.95, .90, 1.0), [(8.2, 50.25), (8.3, 50.15)]),
    'WETTERAU': ((.60, .40, .35), [(8.75, 50.45), (8.9, 50.2)]),
    'HUNSRÜCK': ((1.0, .95, 1.1), [(7.55, 50.15), (7.0, 49.65), (7.7, 50.0)]),
    'RHEINHESSEN': ((.65, .50, .45), [(8.0, 49.85), (8.2, 49.65)]),
    'SAARLAND': ((.90, .80, .80), [(6.6, 49.45), (6.95, 49.4), (7.2, 49.3)]),
    'PFÄLZERWALD': ((.95, .95, 1.0), [(7.7, 49.42), (7.7, 49.22), (8.0, 49.45)]),
    'RHEINEBENE': ((.45, .10, .08), [(8.6, 49.75), (8.6, 49.35), (8.2, 49.15), (8.1, 48.75), (7.9, 48.4), (7.75, 48.1), (7.6, 47.75)]),
    'SPESSART': ((1.05, 1.05, 1.2), [(9.3, 49.92), (9.5, 49.85)]),
    'MAINFRANKEN': ((.90, .85, .85), [(9.8, 49.85), (10.05, 49.8), (10.1, 49.6), (10.4, 49.75)]),
    'KRAICHGAU': ((.85, .70, .70), [(8.95, 49.2), (8.7, 48.92)]),
    'HOHENLOHE': ((.90, .80, .90), [(9.6, 49.2), (10.1, 49.2), (10.2, 49.4)]),
    'FRANKEN': ((.70, .55, .50), [(10.6, 49.28), (10.8, 49.68), (11.3, 49.2)]),
    'FRÄNKISCHE ALB': ((.95, .90, .95), [(11.4, 49.6), (11.5, 49.75), (11.6, 49.3), (11.4, 49.0)]),
    'FICHTELGEBIRGE': ((1.0, 1.0, 1.1), [(11.65, 49.98), (11.8, 50.12)]),
    'OBERPFALZ': ((.90, .80, .85), [(11.9, 49.45), (12.4, 49.6), (11.8, 49.1)]),
    'HALLERTAU': ((.75, .60, .50), [(11.55, 48.6), (11.6, 48.45)]),
    'BAYERISCHER WALD': ((.80, .60, .55), [(12.6, 48.98), (13.2, 48.72), (13.4, 48.55), (12.3, 49.02)]),
    'SCHWÄBISCHE ALB': ((1.0, 1.0, 1.1), [(9.6, 48.6), (9.85, 48.5), (10.15, 48.75), (10.2, 48.95)]),
    'SCHWABEN': ((.65, .45, .35), [(10.1, 48.4), (10.5, 48.42), (11.0, 48.4), (10.15, 48.1)]),
    'ALLGÄU': ((.90, .80, .80), [(10.3, 47.75), (10.55, 47.62), (10.0, 47.85)]),
    'OBERBAYERN': ((.60, .40, .30), [(11.2, 48.08), (10.85, 48.05), (11.3, 48.3)]),
    'CHIEMGAU': ((.80, .60, .50), [(11.9, 47.9), (12.4, 47.85), (12.8, 47.82), (12.2, 47.68)]),
    'BODENSEE': ((.65, .35, .25), [(9.75, 47.6), (9.85, 47.72)]),
}
# Large cities are regions of their own: how far they reach, km.
CITIES = {
    'BERLIN': (13.40, 52.45, 26), 'HAMBURG': (10.0, 53.55, 15), 'MÜNCHEN': (11.57, 48.14, 17), 'KÖLN': (6.97, 50.94, 13), 'FRANKFURT': (8.65, 50.09, 13),
    'STUTTGART': (9.13, 48.73, 13), 'RUHRGEBIET': (7.1, 51.50, 26), 'DÜSSELDORF': (6.85, 51.24, 9), 'NÜRNBERG': (11.10, 49.43, 12), 'LEIPZIG': (12.27, 51.38, 16),
    'DRESDEN': (13.70, 51.07, 11), 'BREMEN': (8.82, 53.07, 11), 'HANNOVER': (9.80, 52.40, 11), 'MANNHEIM': (8.50, 49.49, 9),
}
TOWN = (.55, .15, .12)

# What there is to be seen near the way: where, how far from the road it is
# put, m, and the hill it stands on: how high and how wide.
SIGHTS = [
    ('Dom', 6.958, 50.941, 430, 0, 1), ('Skyline', 8.672, 50.112, 620, 0, 1), ('Alex', 13.409, 52.521, 900, 0, 1), ('Muenster', 9.992, 48.399, 420, 0, 1),
    ('Arena', 11.625, 48.219, 230, 0, 1), ('Dom', 13.03, 51.16, 520, 40, 260), ('Skyline', 11.55, 48.14, 1100, 0, 1),
    ('TvTower', 9.19, 48.756, 500, 60, 500), ('TvTower', 9.976, 53.563, 470, 0, 1), ('TvTower', 7.477, 51.496, 380, 0, 1), ('TvTower', 6.762, 51.218, 450, 0, 1), ('TvTower', 11.039, 49.424, 420, 0, 1), ('TvTower', 13.84, 51.04, 520, 60, 420), ('TvTower', 9.74, 52.37, 430, 0, 1), ('TvTower', 11.554, 48.174, 480, 0, 1), ('TvTower', 6.93, 50.947, 560, 0, 1), ('TvTower', 8.65, 50.135, 480, 0, 1),
    ('Colliery', 7.043, 51.487, 260, 0, 1), ('Colliery', 7.217, 51.488, 240, 0, 1), ('Colliery', 7.05, 51.6, 250, 0, 1), ('Colliery', 6.94, 51.55, 260, 0, 1), ('Colliery', 7.42, 51.6, 270, 0, 1), ('Colliery', 7.13, 49.33, 280, 0, 1),
    ('Cooling', 6.31, 50.84, 900, 0, 1), ('Cooling', 6.67, 50.99, 1000, 0, 1), ('Cooling', 14.45, 51.83, 1100, 0, 1), ('Cooling', 11.95, 51.4, 1000, 0, 1), ('Cooling', 12.37, 51.18, 1000, 0, 1), ('Cooling', 10.40, 48.514, 800, 0, 1), ('Cooling', 7.97, 51.68, 900, 0, 1), ('Cooling', 8.75, 49.36, 950, 0, 1),
    ('Cranes', 8.55, 53.58, 260, 0, 1), ('Cranes', 9.93, 53.52, 220, 0, 1), ('Cranes', 6.74, 51.45, 260, 0, 1), ('Cranes', 12.11, 54.15, 330, 0, 1), ('Cranes', 7.18, 53.35, 260, 0, 1), ('Cranes', 8.45, 49.51, 280, 0, 1), ('Cranes', 8.75, 53.12, 270, 0, 1),
    ('Windmill', 7.35, 53.25, 110, 0, 1), ('Windmill', 7.45, 53.1, -120, 0, 1), ('Windmill', 6.35, 51.8, 105, 0, 1), ('Windmill', 8.7, 53.65, 110, 0, 1), ('Windmill', 9.0, 52.25, 120, 0, 1), ('Windmill', 9.5, 54.6, 95, 0, 1), ('Windmill', 9.9, 54.15, 105, 0, 1), ('Windmill', 12.5, 54.05, 110, 0, 1), ('Windmill', 7.3, 52.8, 105, 0, 1), ('Windmill', 12.85, 52.4, 120, 0, 1), ('Windmill', 6.3, 51.35, 110, 0, 1),
    ('Hercules', 9.393, 51.316, 560, 170, 620),
    ('Castle', 10.306, 50.966, 420, 110, 340), ('Castle', 10.75, 47.557, 520, 190, 420), ('Castle', 9.93, 49.79, 400, 85, 330), ('Castle', 11.03, 50.88, 380, 95, 330), ('Castle', 10.93, 50.86, 460, 80, 300), ('Castle', 7.12, 51.07, 420, 70, 330), ('Castle', 7.22, 50.98, 400, 70, 320), ('Castle', 6.60, 50.5, 420, 100, 360), ('Castle', 8.07, 50.39, 330, 60, 260), ('Castle', 7.80, 49.45, 430, 80, 330), ('Castle', 9.27, 49.12, 420, 80, 320), ('Castle', 11.57, 49.95, 420, 80, 320), ('Castle', 12.07, 47.63, 400, 100, 330), ('Castle', 13.03, 47.8, 560, 120, 360), ('Castle', 9.97, 51.55, 400, 90, 320), ('Castle', 13.95, 50.86, 420, 90, 330), ('Castle', 12.0, 48.98, 430, 60, 300), ('Castle', 10.35, 47.72, 420, 70, 300), ('Castle', 8.33, 50.57, 380, 90, 330), ('Castle', 7.85, 48.47, 480, 130, 380), ('Castle', 8.24, 48.78, 520, 150, 420),
    ('Ruin', 9.70, 48.70, 430, 130, 360), ('Ruin', 7.18, 50.67, 430, 130, 340), ('Ruin', 7.75, 49.95, 420, 100, 320), ('Ruin', 8.65, 49.55, 450, 120, 340), ('Ruin', 7.95, 48.1, 480, 140, 380), ('Ruin', 11.35, 49.55, 400, 90, 300), ('Ruin', 9.85, 50.4, 430, 120, 350), ('Ruin', 7.6, 51.35, 400, 90, 320), ('Ruin', 6.6, 49.55, 420, 90, 320),
]


def fetch(name, make):
    path = os.path.join(CACHE, name)
    if not os.path.exists(path):
        print('fetching', name, file=sys.stderr)
        text = make()
        with open(path, 'w') as f:
            f.write(text)
    with open(path) as f:
        return json.load(f, object_hook=lambda d: (d['lon'], d['lat']) if d.keys() == {'lat', 'lon'} else d)


def get(url, data=None):
    request = urllib.request.Request(url, data, {'User-Agent': 'autobahn-data-script/1.0'})
    with urllib.request.urlopen(request, timeout=600) as answer:
        return answer.read().decode()


def overpass(query):
    return lambda: get('https://overpass-api.de/api/interpreter', urllib.parse.urlencode({'data': '[out:json][timeout:500][maxsize:1000000000];' + AREA + query}).encode())


def far(a, b):
    """Kilometres between two places; close enough within Germany."""
    return math.hypot((a[0] - b[0]) * 111.32 * math.cos(math.radians((a[1] + b[1]) / 2)), (a[1] - b[1]) * 111.2)


def smooth(a, b, x):
    t = min(max((x - a) / (b - a), 0), 1)
    return t * t * (3 - 2 * t)


class Network:
    def __init__(self, elements):
        ends = set()
        for e in elements:
            ends |= {e['geometry'][0], e['geometry'][-1]}
        self.edges = defaultdict(list)
        for e in elements:
            line, tags, start = e['geometry'], e['tags'], 0
            road = tags['highway'] == 'motorway'
            refs = {r.replace(' ', '') for r in tags.get('ref', '').split(';')} if road else set()
            for i in range(1, len(line)):
                if line[i] in ends or i == len(line) - 1:
                    part = line[start:i + 1]
                    long = sum(far(a, b) for a, b in zip(part, part[1:]))
                    self.edges[part[0]].append((part[-1], long, refs, tags, part))
                    self.edges[part[-1]].append((part[0], long, refs, tags, part[::-1]))
                    start = i

    def near(self, place, refs):
        return min((n for n, all in self.edges.items() if any(e[2] & refs for e in all)), key=lambda n: far(n, place))

    def path(self, a, b, refs):
        best, came, queue = {a: 0}, {}, [(0, a)]
        while queue:
            d, n = heapq.heappop(queue)
            if n == b:
                break
            if d > best[n]:
                continue
            for edge in self.edges[n]:
                cost = d + edge[1] * (1 if edge[2] & refs else 3 if edge[2] else 4)
                if cost < best.get(edge[0], 1e9):
                    best[edge[0]], came[edge[0]] = cost, (n, edge)
                    heapq.heappush(queue, (cost, edge[0]))
        if b not in came:
            return None
        out = []
        while b != a:
            b, edge = came[b]
            out.append(edge)
        return out[::-1]


class Course:
    """A way from end to end: its points, how far along they are, and the tags there."""

    def __init__(self, network, refs, via):
        self.points, self.km, self.tags = [], [], []
        spots = [v if v == JUMP else network.near(v, refs) for v in via]
        for i in range(len(spots) - 1):
            if JUMP in spots[i:i + 2]:
                continue
            path = network.path(spots[i], spots[i + 1], refs)
            assert path, f'no way from {spots[i]} to {spots[i + 1]}'
            for edge in path:
                self.add(edge[4], edge[3])
            if spots[i + 2:i + 3] == [JUMP]:
                # Along other roads: a quarter longer than straight.
                a, b = spots[i + 1], spots[i + 3]
                self.add([(a[0] + (b[0] - a[0]) * k / 20, a[1] + (b[1] - a[1]) * k / 20) for k in range(21)], {}, 1.25)
        self.long = self.km[-1]
        self.cells = {(int(x / .4), int(y / .25)) for x, y in self.points}

    def add(self, line, tags, more=1.0):
        for i, p in enumerate(line):
            if self.points and i == 0:
                continue
            self.km.append(self.km[-1] + far(self.points[-1], p) * more if self.points else 0.0)
            self.points.append(p)
            self.tags.append(tags)

    def index(self, km):
        low, high = 0, len(self.km) - 1
        while low < high:
            mid = (low + high) // 2
            low, high = (mid + 1, high) if self.km[mid] < km else (low, mid)
        return low

    def at(self, km):
        return self.points[self.index(km)]

    def nearest(self, place):
        x, y = int(place[0] / .4), int(place[1] / .25)
        if not any((x + i, y + j) in self.cells for i in (-1, 0, 1) for j in (-1, 0, 1)):
            return 0.0, 999.0
        square = lambda i: (self.points[i][0] - place[0]) ** 2 * .4 + (self.points[i][1] - place[1]) ** 2
        # Roughly first, then closely.
        rough = min(range(0, len(self.points), 25), key=square)
        i = min(range(max(rough - 50, 0), min(rough + 50, len(self.points))), key=square)
        return self.km[i], far(self.points[i], place)

    def side(self, place):
        """1 right of the way, -1 left."""
        km, _ = self.nearest(place)
        a, b = self.at(max(km - 4, 0)), self.at(min(km + 4, self.long))
        cross = (b[0] - a[0]) * (place[1] - a[1]) - (b[1] - a[1]) * (place[0] - a[0])
        return -1 if cross > 0 else 1

    def runs(self, tag):
        """Stretches where `tags` say so: from, to, the names there."""
        found = []
        for i in range(1, len(self.km)):
            tags = self.tags[i]
            if tags.get(tag, 'no') in ('no', 'building_passage', 'avalanche_protector'):
                continue
            a, b = self.km[i - 1], self.km[i]
            name = tags.get(tag + ':name') or (tags.get('name') if tag == 'tunnel' else None)
            if found and a - found[-1][1] < 0.15:
                found[-1][1] = b
                found[-1][2] |= {name}
            else:
                found.append([a, b, {name}])
        return [(a, b, next((n for n in names if n), None)) for a, b, names in found]


def stretches(what, least):
    """Cuts a row of things into stretches of at least `least` that are mostly
    one thing each, with as few exceptions as can be: [from, what], ..."""
    n = len(what)
    best = [(0.0, 0, None)] + [(1e9, 0, None)] * n
    for i in range(n):
        if best[i][0] > 1e8:
            continue
        count, most = Counter(), None
        for j in range(i, n):
            count[what[j]] += 1
            if most is None or count[what[j]] > count[most]:
                most = what[j]
            long = j + 1 - i
            if long >= least or (i == 0 and j == n - 1):
                cost = best[i][0] + long - count[most] + 1.0
                if cost < best[j + 1][0]:
                    best[j + 1] = (cost, i, most)
    marks, j = [], n
    while j > 0:
        marks.append([best[j][1], best[j][2]])
        j = best[j][1]
    marks.reverse()
    return [m for i, m in enumerate(marks) if i == 0 or m[1] != marks[i - 1][1]]


def region(place):
    for name, (x, y, reach) in CITIES.items():
        if far(place, (x, y)) < reach:
            return name
    return min(((far(place, p), name) for name, (_, all) in REGIONS.items() for p in all))[1]


def limits(course):
    def speed(tags):
        s = tags.get('maxspeed', 'none')
        return min(max(int(s), 60), 130) if s.isdigit() else 999
    votes = defaultdict(Counter)
    for i in range(1, len(course.km)):
        votes[int(course.km[i])][speed(course.tags[i])] += course.km[i] - course.km[i - 1]
    fast = [votes[k].most_common(1)[0][0] if k in votes else 999 for k in range(int(course.long) + 1)]
    marks = [[k / SCALE, kmh if kmh > 130 else round(kmh / 10 + .01) * 10 if kmh > 65 else 60] for k, kmh in stretches(fast, 5)]
    marks.append([course.long / SCALE, None])
    return [(a, b, kmh) for (a, kmh), (b, _) in zip(marks, marks[1:]) if kmh <= 130]


def heights(places):
    path = os.path.join(CACHE, 'heights.json')
    known = json.load(open(path)) if os.path.exists(path) else {}
    key = lambda p: f'{p[1]:.4f},{p[0]:.4f}'
    want = list(dict.fromkeys(key(p) for p in places if key(p) not in known))
    for i in range(0, len(want), 100):
        print(f'heights {i} of {len(want)}', file=sys.stderr)
        answer = json.loads(get('https://api.opentopodata.org/v1/eudem25m?locations=' + '|'.join(want[i:i + 100])))
        known.update({k: r['elevation'] or 0.0 for k, r in zip(want[i:i + 100], answer['results'])})
        json.dump(known, open(path, 'w'))
        time.sleep(1.1)
    return [known[key(p)] for p in places]


def written(name):
    name = re.sub(r' (am|im|an der|in der|in|ob der|bei|\((?!Oder)).*', '', name)
    name = re.sub(r'^Lutherstadt |^Hansestadt ', '', name).split('/')[0]
    return name.upper()


RIVERS = 'Rhein Main Mosel Neckar Donau Elbe Weser Ems Saale Mulde Lahn Ruhr Sieg Fulda Werra Leine Aller Oder Havel Spree Inn Iller Lech Isar Altmühl Kocher Jagst Tauber Saar Nahe Ahr Wupper Lenne Volme Dill Trave Peene Warnow Wakenitz Recknitz Trebel Elster Neiße Regen Naab Pegnitz Regnitz Rednitz Aisch Sulm Enz Nagold Fils Salzach Mangfall Lippe Hunte Hase Oker Bode Unstrut Gera Ilm Zschopau Triebisch Wiesent Sauer Lieser Ohm Glems Rems Würm Leiblach Argen Schmutter Prien Traun Müglitz Seidewitz Gottleuba Ucker'.split()


def crossed(name):
    """What a bridge crosses, for its sign, and half how wide the water is, m."""
    name = (name or '').replace('-', ' ').replace('Elbe Seitenkanal', 'Kanal')
    if re.search('[Kk]anal', name):
        return 'KANAL', 24
    for river in sorted(RIVERS, key=len, reverse=True):
        if re.search(rf'\b{river}(tal|bachtal|flut|vorland)?(brücke|\b)', name) or river.lower() + 'brücke' in name.lower() or river.lower() + 'talbrücke' in name.lower():
            wide = {'Rhein': 60, 'Donau': 40, 'Elbe': 55, 'Weser': 42, 'Main': 40, 'Mosel': 40, 'Neckar': 32, 'Oder': 45, 'Inn': 38, 'Ems': 26, 'Saar': 28, 'Ruhr': 24, 'Isar': 24, 'Lech': 26, 'Havel': 34}
            return river.upper(), wide.get(river, 11)
    # A valley bridge, by its valley.
    m = re.search(r'^(?:Talbrücke |Viadukt )?([A-ZÄÖÜ][a-zäöüß]+)', name)
    return (re.sub('(tal)?(brücke|viadukt)$', '', m.group(1)).upper() if m else None), 5


def main():
    motorways = fetch('motorway.json', overpass('way[highway~"^motorway(_link)?$"](area.d);out tags geom;'))['elements']
    places = fetch('places.json', overpass('(node[place=city](area.d);node[place=town][population](if:number(t["population"])>15000)(area.d););out;'))['elements']
    junctions = fetch('junctions.json', overpass('node[highway=motorway_junction][name~"[Kk]reuz|[Dd]reieck"](area.d);out;'))['elements']
    cameras = fetch('cameras.json', overpass('node[highway=speed_camera](area.d);out skel;'))['elements']
    world = fetch('ne.json', lambda: get('https://raw.githubusercontent.com/nvkelso/natural-earth-vector/master/geojson/ne_50m_admin_0_countries.geojson'))
    network = Network(motorways)
    del motorways
    cities = []
    for c in places:
        digits = re.sub(r'\D', '', c['tags'].get('population', ''))
        cities.append((int(digits or 0), written(c['tags'].get('name:de') or c['tags']['name']), (c['lon'], c['lat'])))
    cities.sort(reverse=True)

    out = []
    for key, name, roads, via, ends, beyond, abroad in WAYS:
        course = Course(network, set(roads.split()), via)
        long = course.long
        end = long / SCALE

        # The cities passed, the largest first where they lie close.
        stops = [(0.0, ends[0], .3, via[0]), (long, ends[1], .3, via[-1])]
        for people, city, at in cities:
            if any(city == s[1] for s in stops):
                continue
            km, off = course.nearest(at)
            reach = 30 if people > 9e5 else 20 if people > 4e5 else 16 if people > 5e4 else 11
            apart = 9 if people > 3e5 else 14 if people > 9e4 else 22
            if off < reach and all(abs(km - s[0]) > apart for s in stops):
                size = min(.25 + .55 * math.sqrt(people / 5e5), .95) * (1 - .5 * smooth(5, 20, off))
                stops.append((km, city, size, at))
        stops.sort()

        marks = [[k * 2 / SCALE, name] for k, name in stretches([region(course.at(k * 2)) for k in range(int(long / 2) + 1)], 9)]
        # A city has room for its blocks: gentle roads there.
        swings = [(m[0], REGIONS[m[1]][0] if m[1] in REGIONS else TOWN) for m in marks]

        # How high it is: every two kilometres, smoothed over some six.
        steps = int(long / 2) + 2
        raw = heights([course.at(min(k * 2, long)) for k in range(steps)])
        ground = []
        for k in range(steps):
            near = [(raw[min(max(j, 0), steps - 1)], math.exp(-((j - k) / 2.0) ** 2)) for j in range(k - 5, k + 6)]
            ground.append(sum(h * w for h, w in near) / sum(w for _, w in near))

        # Tunnels first, bridges where there is room beside them.
        tunnels = []
        for a, b, called in course.runs('tunnel'):
            km, size = (a + b) / 2 / SCALE, b - a
            if size < .28 or not 2.5 < km < end - 2.5 or any(abs(km - t[1]) < 2.6 for t in tunnels):
                continue
            called = re.sub(r'\(.*\)|Weströhre|Oströhre|Nordröhre|Südröhre|Röhre.*', '', called or 'Tunnel').strip()
            under = any(w in called for w in ('Elb', 'Ems', 'Warnow', 'Trave'))
            tunnels.append((written(called), km, min(max(2 * round(size / SCALE / .512), 2), 6), 19.0 if under else 0.0, 0.0 if under else 17.0, size))
        bridges = []
        for a, b, called in sorted(course.runs('bridge'), key=lambda r: r[0] - r[1]):
            km, size = (a + b) / 2 / SCALE, b - a
            half = min(max(size / SCALE * 1000 / 2 * 2.2, 300.0), 460.0)
            what, water = crossed(called)
            if size < .33 or not what or not 1.8 < km < end - 1.8 or len(bridges) >= end / 9 + 2:
                continue
            if any(abs(km - t[1]) < 1.7 + t[2] * .13 for t in tunnels) or any(abs(km - s[1]) < 2.6 for s in bridges):
                continue
            low = heights([course.at((a + b) / 2), course.at(a - .1), course.at(b + .1)])
            deep = min(max((low[1] + low[2]) / 2 - low[0], 14.0), 58.0)
            # Over a river in the plain the road climbs to its bridge.
            lift = 0.0 if deep > 20 else 14.0
            bridges.append((what, km, half, lift, deep if deep > 20 else 6.0, float(water)))
        bridges.sort(key=lambda b: b[1])

        slow = limits(course)
        flashes = []
        for c in cameras:
            c = c if isinstance(c, tuple) else (c['lon'], c['lat'])
            km, off = course.nearest(c)
            km /= SCALE
            if off < .04 and any(a + .2 < km < b - .2 and s <= 120 for a, b, s in slow) and all(abs(km - f[0]) > 2.0 for f in flashes):
                flashes.append((km, 1.0 if len(flashes) % 2 == 0 else -1.0))
        flashes.sort()

        # Every junction with another autobahn once, by its name.
        crosses = []
        for j in junctions:
            km, off = course.nearest((j['lon'], j['lat']))
            called = next((n for n in j['tags']['name'].split(';') if re.search('[Kk]reuz|[Dd]reieck', n)), '')
            called = written(re.sub(r'^(Autobahn)?(kreuz|dreieck|Kreuz|Dreieck) ?', lambda m: ('Kreuz ' if 'reuz' in m[0] else 'Dreieck '), re.sub(r'\(.*\)', '', called)).strip())
            km /= SCALE
            if off > .25 or not .8 < km < end - .8 or len(called) > 30 or any(called == c[1] or abs(c[0] - km) < .5 for c in crosses):
                continue
            crosses.append((km, called))
        crosses.sort()

        names = [None] * (int(long) + 1)
        for i in range(1, len(course.km)):
            refs = [r.replace(' ', '') for r in course.tags[i].get('ref', '').split(';') if r.replace(' ', '') in roads.split()]
            if refs:
                names[int(course.km[i])] = refs[0]
        for k in range(1, len(names)):
            names[k] = names[k] or names[k - 1]
        first = next(n for n in names if n)
        names = [[k / SCALE, n] for k, n in stretches([n or first for n in names], 4)]

        seen = []
        for kind, x, y, aside, high, wide in SIGHTS:
            km, off = course.nearest((x, y))
            km = min(max(km / SCALE, 1.0), end - 1.0)
            if off > (26 if kind in ('Alex', 'Skyline', 'Cooling', 'Hercules') else 13):
                continue
            # Not on a bridge, in a tunnel, or on top of another.
            for _ in range(12):
                bad = [b[1] for b in bridges if abs(b[1] - km) < .75 + wide / 1000] + [t[1] for t in tunnels if abs(t[1] - km) < .9 + t[2] * .13 + wide / 1000] + [s[1] for s in seen if abs(s[1] - km) < .8]
                if not bad:
                    break
                km += .25 if km >= bad[0] else -.25
            if bad or not .8 < km < end - .8:
                continue
            seen.append((kind, km, abs(aside) * course.side((x, y)), high, wide))
        seen.sort(key=lambda s: s[1])

        f = lambda x: f'{x:.2f}'.rstrip('0').rstrip('.') if x != int(x) else f'{x:.1f}'
        q = lambda s: json.dumps(s, ensure_ascii=False)
        rows = lambda all, per=6: ''.join('\n            ' + ' '.join(all[i:i + per]) for i in range(0, len(all), per)) + '\n        '
        a, b = course.at(0), course.at(long)
        origin = (via[0][0] - (via[1][0] - via[0][0]) * .1, via[0][1] - (via[1][1] - via[0][1]) * .1)
        last = (b[0] + (b[0] - course.at(long - 30)[0]), b[1] + (b[1] - course.at(long - 30)[1]))
        cities_ = [(-60 / SCALE, beyond[0], 0.0, origin)] + [(s[0] / SCALE, s[1], s[2], s[3]) for s in stops] + [(end + 70 / SCALE, beyond[1], 0.0, last)]
        line = [course.at(min(k * 8, long)) for k in range(int(long / 8) + 1)]
        out.append(f'''    (
        key: {q(key)}, name: {q(name)}, abroad: ({q(abroad[0])}, {q(abroad[1])}),
        roads: [{', '.join(f'({f(k)}, {q(n)})' for k, n in names)}],
        places: [{rows([f'(name: {q(n)}, km: {f(k)}, size: {f(s)}, at: ({p[0]:.2f}, {p[1]:.2f})),' for k, n, s, p in cities_], 3)}],
        line: [{rows([f'({p[0]:.2f}, {p[1]:.2f}),' for p in line], 12)}],
        ground: [{rows([f'{h:.0f},' for h in ground], 30)}],
        regions: [{rows([f'({f(k)}, {q(n)}),' for k, n in marks])}],
        swings: [{rows([f'({f(k)}, ({f(s[0])}, {f(s[1])}, {f(s[2])})),' for k, s in swings])}],
        bridges: [{rows([f'(name: {q(n)}, km: {f(k)}, half: {h:.0f}.0, lift: {f(r)}, depth: {d:.0f}.0, water: {f(w)}),' for n, k, h, r, d, w in bridges], 2)}],
        tunnels: [{rows([f'(name: {q(n)}, km: {f(k)}, long: {l}, dig: {f(d)}, hill: {f(h)}),' for n, k, l, d, h, _ in tunnels], 2)}],
        limits: [{rows([f'({f(x)}, {f(y)}, {s}),' for x, y, s in slow])}],
        cameras: [{rows([f'({f(k)}, {f(w)}),' for k, w in flashes])}],
        crossings: [{rows([f'({f(k)}, {q(n)}),' for k, n in crosses], 4)}],
        sights: [{rows([f'(kind: {k}, km: {f(m)}, aside: {f(s)}, hill: ({f(h)}, {f(w)})),' for k, m, s, h, w in seen], 3)}],
    ),''')
        print(f'{name}: {long:.0f} km, {len(stops)} cities, {len(bridges)} bridges, {len(tunnels)} tunnels, {len(slow)} limits, {len(flashes)} cameras, {len(crosses)} junctions, {len(seen)} sights, {min(ground):.0f} to {max(ground):.0f} m', file=sys.stderr)
        print('   ', ' '.join(f'{s[1]}@{s[0]:.0f}' for s in stops), file=sys.stderr)
        print('   ', ' '.join(f'{m[1]}@{m[0]:.0f}' for m in marks), file=sys.stderr)

    germany = next(c for c in world['features'] if c['properties']['ADMIN'] == 'Germany')
    # The country and its larger islands.
    rings = [r[0] for r in sorted(germany['geometry']['coordinates'], key=lambda r: -len(r[0]))]
    head = '''// Made by tools/autobahnen.py, by hand no longer than until it runs again.
// Roads, cities, limits, junctions: (c) OpenStreetMap contributors, under the
// Open Database License (opendatacommons.org/licenses/odbl); so is this file.
// Heights: EU-DEM, European Union, Copernicus. The border: Natural Earth.
'''
    with open('data/autobahnen.ron', 'w') as f:
        f.write(head + '[\n' + '\n'.join(out) + '\n]\n')
    with open('data/germany.ron', 'w') as f:
        f.write('// Germany and its larger islands, longitude and latitude. Natural Earth, public domain.\n[\n')
        for ring in rings:
            ring = ring[:-1]
            f.write('    [\n' + ''.join('        ' + ' '.join(f'({x:.2f}, {y:.2f}),' for x, y in ring[i:i + 12]) + '\n' for i in range(0, len(ring), 12)) + '    ],\n')
        f.write(']\n')


main()
