"""Brings the data and pictures of Create Crafts & Additions (MRH, MIT) into this mod, in the format of this
game version. Only for what is listed in BLOCKS and ITEMS below: a recipe that needs anything else is left
out until that block exists here.
Usage: python tools/import_crafts_additions.py ../Crafts-and-Additions-source"""
import glob, json, os, re, shutil, sys

SRC, NS = sys.argv[1], "createaddition"
FACING4 = {"type": "enum", "values": ["north", "east", "south", "west"]}
BOOL = {"type": "boolean"}


def block(template, props=None, states=None, default=None, shape=None, **more):
    j = {"template": template}
    if props: j["properties"] = props
    if states: j["state_properties"], j["default_state"] = states, default
    if shape: j["shapes"] = {"default": [[v / 16 for v in b] for b in shape]}
    return j | more


def six(*boxes):
    """Boxes (in pixels, with the block facing up) for every `facing`."""
    turn = {"up": lambda x, y, z: (x, y, z), "down": lambda x, y, z: (x, 16 - y, z), "south": lambda x, y, z: (x, z, y), "north": lambda x, y, z: (x, z, 16 - y),
            "east": lambda x, y, z: (y, z, x), "west": lambda x, y, z: (16 - y, z, x)}
    out = {}
    for f, t in turn.items():
        out[f] = []
        for b in boxes:
            p, q = t(*b[:3]), t(*b[3:])
            out[f].append([v / 16 for v in [*map(min, p, q), *map(max, p, q)]])
    return {"properties": ["facing"], "values": out}


FACING6 = {"type": "enum", "values": ["up", "down", "north", "south", "west", "east"]}
STONE = {"hardness": 1.5, "explosion_resistance": 6.0, "occludes": False, "requires_tool": False, "sounds": "minecraft:stone"}
METAL = {"hardness": 3.0, "explosion_resistance": 6.0, "occludes": False, "requires_tool": False, "sounds": "minecraft:gold_block"}


def connector(*boxes, **states):
    flip = six(*boxes)
    # The shape points away from what it sits on.
    other = {"up": "down", "down": "up", "north": "south", "south": "north", "east": "west", "west": "east"}
    flip["values"] = {f: flip["values"][other[f]] for f in flip["values"]}
    return block("minecraft:stone", STONE | states.pop("props", {}), {"facing": FACING6, "mode": {"type": "enum", "values": ["push", "pull", "none", "passive"]},
        "variant": {"type": "enum", "values": ["default", "girder"]}} | states, {"facing": "north", "mode": "none", "variant": "default"} | {k: "false" for k in states}, shapes=flip)


BLOCKS = {
    "electric_motor": block("minecraft:stone", METAL, {"facing": FACING6, "powered": BOOL}, {"facing": "north", "powered": "false"},
                            shapes=six([0, 5, 0, 16, 11, 16], [3, 0, 3, 13, 14, 13])),
    "alternator": block("minecraft:stone", METAL, {"facing": FACING6}, {"facing": "north"}, shapes=six([0, 3, 0, 16, 13, 16], [2, 2, 2, 14, 14, 14])),
    "creative_energy": block("minecraft:stone", METAL, shape=[[1, 0, 1, 15, 16, 15], [0, 2, 0, 16, 14, 16]]),
    "connector": connector([6, 0, 6, 10, 5, 10]),
    "small_light_connector": connector([6, 0, 6, 10, 5, 10], [5, 4, 5, 11, 10, 11], powered=BOOL) | {"state_light": {"properties": ["powered"], "values": {"true": 15, "false": 0}}},
    "large_connector": connector([5, 0, 5, 11, 7, 11]),
    "electrum_block": block("minecraft:gold_block", {"map_color": 18}),
    "biomass_pellet_block": block("minecraft:dried_kelp_block", {"map_color": 27}),
    "chocolate_cake": block("minecraft:cake"),
    "honey_cake": block("minecraft:cake"),
    "barbed_wire": block("minecraft:cobweb", {"hardness": 4.0, "explosion_resistance": 4.0, "requires_tool": True},
                         {"facing": FACING4, "vertical": BOOL, "waterlogged": BOOL}, {"facing": "north", "vertical": "false", "waterlogged": "false"}),
    "rolling_mill": block("minecraft:heavy_core", {"hardness": 1.5, "explosion_resistance": 6.0, "occludes": False, "requires_tool": False, "sounds": "minecraft:stone"},
                          {"facing": FACING4}, {"facing": "north"}, [[0, 0, 0, 16, 5, 16], [2, 0, 2, 14, 16, 14]]),
}
FUEL = {"biomass_pellet": 6400}
STACKS = {"capacitor": 16, "biomass": 16, "straw": 16, "electrum_amulet": 1}
ITEMS = ["capacitor", "diamond_grit", "biomass", "biomass_pellet", "electrum_ingot", "electrum_nugget", "electrum_sheet", "zinc_sheet",
         "copper_wire", "iron_wire", "gold_wire", "electrum_wire", "spool", "copper_spool", "gold_spool", "electrum_spool", "festive_spool",
         "copper_rod", "iron_rod", "gold_rod", "electrum_rod", "brass_rod", "cake_base", "cake_base_baked", "straw"]
FLUIDS = ["seed_oil", "bioethanol"]
HAVE = {f"{NS}:{n}" for n in [*BLOCKS, *ITEMS, *FLUIDS, *(f + "_bucket" for f in FLUIDS)]}
# Recipe types that exist here.
TYPES = {"minecraft:crafting_shaped", "minecraft:crafting_shapeless", "minecraft:smoking", "create:mixing", "create:compacting", "create:filling",
         "create:crushing", "create:pressing", "create:mechanical_crafting", f"{NS}:rolling"}
SWITCH = {"type": "physblock:addon", "mod": NS}

theirs, assets = {}, {}
for r in ("generated", "main"):
    for kind, out in (("data", theirs), ("assets", assets)):
        base = f"{SRC}/src/{r}/resources/{kind}"
        for p, _, files in os.walk(base):
            for f in files:
                out[os.path.relpath(os.path.join(p, f), base).replace("\\", "/")] = os.path.join(p, f)


TAGS = {f"{NS}:" + r.split("/", 3)[3][:-5] for r in theirs if r.startswith(f"{NS}/tags/")}


def load(p):
    with open(p, encoding="utf-8-sig") as f:
        return json.load(f)


def write(p, j):
    os.makedirs(os.path.dirname(p), exist_ok=True)
    with open(p, "w", encoding="utf-8", newline="\n") as f:
        json.dump(j, f, indent=2, ensure_ascii=False)
        f.write("\n")


def ids(j):
    """Every name of this mod in a file."""
    if isinstance(j, dict): return set().union(*map(ids, j.values())) if j else set()
    if isinstance(j, list): return set().union(*map(ids, j)) if j else set()
    return {j.lstrip("#")} if isinstance(j, str) and j.lstrip("#").startswith(NS + ":") else set()


def ingredient(v):
    if isinstance(v, list): return [ingredient(x) for x in v]
    if v.get("type") == "neoforge:tag": return {"amount": v["amount"], "tag": v["tag"]}
    if v.get("type") in ("neoforge:single", "fluid_stack"): return {"amount": v["amount"], "fluid": v["fluid"]}
    if v.get("type"): raise SystemExit("an ingredient this script does not know: " + json.dumps(v))
    return "#" + v["tag"] if "tag" in v else v["item"]


def recipe(j):
    j = dict(j)
    if "key" in j: j["key"] = {k: ingredient(v) for k, v in j["key"].items()}
    if "ingredients" in j: j["ingredients"] = ingredient(j["ingredients"])
    if "ingredient" in j: j["ingredient"] = ingredient(j["ingredient"])
    return j


def loot(j):
    pools = []
    for pool in j.get("pools", []):
        if set(pool) - {"rolls", "bonus_rolls", "entries", "conditions"} or any(set(e) - {"type", "name"} for e in pool["entries"]) \
                or [c["condition"] for c in pool.get("conditions", [])] not in ([], ["minecraft:survives_explosion"]):
            raise SystemExit("a loot table this script does not know: " + json.dumps(j))
        q = {"rolls": pool["rolls"], "entries": pool["entries"]}
        if pool.get("conditions"): q["condition"] = {"type": "minecraft:survives_explosion"}
        pools.append(q)
    return {"type": j["type"], "pools": pools}


for d in (f"data/{NS}", f"assets/{NS}"):
    shutil.rmtree(d, ignore_errors=True)

for n, j in BLOCKS.items():
    write(f"data/{NS}/horizon/block/{n}.json", j)
for n in ITEMS:
    j = {"template": "minecraft:paper"}
    if n in STACKS: j["max_stack_size"] = STACKS[n]
    if n in FUEL: j["components"] = {"minecraft:cooking_fuel": {"burn_time": FUEL[n], "speed_multiplier": 1.0}}
    write(f"data/{NS}/horizon/item/{n}.json", j)
for n in FLUIDS:
    write(f"data/{NS}/horizon/fluid/{n}.json", {"sprite": f"{NS}:fluid/{n}_still", "world": {"tick_delay": 15, "drop_off": 2, "slope_find_distance": 4,  # theirs: 6, the game takes at most 4
        "source_conversion": False, "bucket": True}})

skipped, kept, recipes = [], 0, set()
for rel, p in sorted(theirs.items()):
    if "/recipe/" not in rel: continue
    j = load(p)
    conds = j.get("neoforge:conditions", [])
    if "/compat/" in rel or j.get("type") not in TYPES or ids(j.get("results", j.get("result"))) - HAVE \
            or ids({k: v for k, v in j.items() if k != "type"}) - HAVE - TAGS:
        skipped.append(rel)
        continue
    j = recipe(j)
    j.pop("neoforge:conditions", None)
    ns, rest = rel.split("/recipe/")
    out = {"neoforge:conditions": [SWITCH, *conds], **j}
    # What they add under Create's own name goes under theirs, so that Create's files stay as they are.
    name = rest if ns == NS else f"{ns}/{rest}"
    write(f"data/{NS}/recipe/{name}", out)
    recipes.add(f"{NS}:{name[:-5]}")
    kept += 1
for rel, p in sorted(theirs.items()):
    if rel.startswith(f"{NS}/loot_table/blocks/") and os.path.basename(rel)[:-5] in BLOCKS:
        write("data/" + rel, loot(load(p)))
    elif rel.startswith(f"{NS}/damage_type/barbed_wire"):
        write("data/" + rel, load(p))
    elif rel.startswith(f"{NS}/advancement/recipes/"):
        j = load(p)
        if set(j["rewards"]["recipes"]) <= recipes:
            for c in j["criteria"].values():
                for i in c["conditions"].get("items", []):
                    if isinstance(i, dict) and isinstance(i.get("items"), list) and len(i["items"]) == 1: i["items"] = i["items"][0]
                if isinstance(c["conditions"].get("recipe"), str): c["conditions"]["recipes"] = c["conditions"].pop("recipe")
            write("data/" + rel, {"neoforge:conditions": [SWITCH], **j})
    elif "/tags/" in rel and rel.split("/")[0] in ("c", "minecraft", "create", NS):
        old = load(f"data/{rel}")["values"] if os.path.exists(f"data/{rel}") else []
        name = lambda v: v["id"] if isinstance(v, dict) else v
        new = [v for v in load(p)["values"] if name(v) in HAVE or name(v).startswith(("#", "minecraft:", "create:"))]
        new = [v for v in new if name(v) not in map(name, old)]
        if new: write(f"data/{rel}", {"values": old + new})

# Only the models and pictures of what is ported, or named in the code: several of the others have the shape of a
# model of Create, which may not be passed on.
def refs(text): return set(re.findall(NS + r":([a-z0-9_/]+)", text))
code = "".join(open(p, encoding="utf-8").read() for p in glob.glob("src/addons/crafts*", recursive=True) + glob.glob("src/addons/crafts/*") if p.endswith(".rs"))
todo = {f"item/{n}" for n in [*ITEMS, *BLOCKS, *(f + "_bucket" for f in FLUIDS)]} | {r for r in refs(code) if "/" in r} | {f"fluid/{n}_{k}" for n in FLUIDS for k in ("still", "flow")}
for n in BLOCKS:
    if f"{NS}/blockstates/{n}.json" in assets: todo |= refs(open(assets[f"{NS}/blockstates/{n}.json"], encoding="utf-8").read())
used = set()
while todo:
    r = todo.pop()
    for rel in (f"{NS}/models/{r}.json", f"{NS}/textures/{r}.png", f"{NS}/textures/{r}.png.mcmeta"):
        if rel in assets and rel not in used:
            used.add(rel)
            if rel.endswith(".json"): todo |= refs(open(assets[rel], encoding="utf-8").read())
shape = lambda p: json.dumps([[e["from"], e["to"]] for e in load(p).get("elements", [])])
theirs = {shape(p): p for p in glob.glob("../Create-mc1.21.1-dev/src/main/resources/assets/create/models/**/*.json", recursive=True)}
for rel in sorted(used):
    if "/models/" in rel and shape(assets[rel]) in theirs and len(load(assets[rel]).get("elements", [])) > 1: print("SHAPE OF CREATE:", rel, theirs[shape(assets[rel])].split("models")[-1])
for d in ("models", "textures"): shutil.rmtree(f"assets/{NS}/{d}", ignore_errors=True)

# Blockstates, models, pictures, sounds, texts.
for rel, p in sorted(assets.items()):
    kind, name = rel.split("/")[1:3] if rel.count("/") > 1 else (rel.split("/")[1], "")
    if rel.split("/")[0] != NS or kind in ("ponder", "sounds", "atlases") or kind == "sounds.json": continue
    if rel.endswith(".py"): continue
    if kind in ("models", "textures") and rel not in used and not rel.startswith(f"{NS}/textures/gui/"): continue
    if kind == "blockstates" and name[:-5] not in BLOCKS: continue
    os.makedirs(os.path.dirname(f"assets/{rel}"), exist_ok=True)
    shutil.copyfile(p, f"assets/{rel}")
for n in [*ITEMS, *BLOCKS, *(f + "_bucket" for f in FLUIDS)]:
    if f"{NS}/models/item/{n}.json" not in assets: print("no item model:", n)
    write(f"assets/{NS}/items/{n}.json", {"model": {"type": "minecraft:model", "model": f"{NS}:item/{n}"}})
# Their creative tab (items in the order they were registered), and the pictures of the fluids.
write(f"data/physblock/horizon/creative_tab/{NS}.json", {"title": "Create Crafts & Additions", "icon": f"{NS}:rolling_mill",
    "items": [f"{NS}:{n}" for n in [*BLOCKS, *ITEMS, *(f + "_bucket" for f in FLUIDS)]]})
ATLAS = "assets/minecraft/atlases/blocks.json"
j = load(ATLAS)
have = {s.get("resource") for s in j["sources"]}
j["sources"] += [{"type": "minecraft:single", "resource": r} for n in FLUIDS for r in (f"{NS}:fluid/{n}_still", f"{NS}:fluid/{n}_flow") if r not in have]
write(ATLAS, j)
print(kept, "recipes,", len(skipped), "left out")
if "-v" in sys.argv: print("\n".join(s for s in skipped if "/compat/" not in s and "/charging/" not in s and "/liquid_burning/" not in s))
