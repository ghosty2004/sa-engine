#!/usr/bin/env python3
"""Generates the CORPUS-2 input programs (tools/e2e/programs/{cheat-themes,cheat-vehicles,script-world,missions,
missions-2,missions-3,side-jobs}.txt).

  tools/e2e/gen-programs.py            write them
  tools/e2e/gen-programs.py --check    exit 1 if a written program differs from what this script generates

cheat-themes / cheat-vehicles type cheats on the keyboard (one key per two frames). The others run short
SCM blocks on one script thread through harness pokes (`poke=0xADDR:0xVV`, applied at a frame boundary and stored in
the recording header): the block's bytes are poked into the unused tail of the MAIN.SCM block (CTheScripts::ScriptSpace
[MainScriptSize = 194125, 200000) holds the copy of mission 0's code that CTheScripts::Init reads with the main
script; missions are loaded from the file into the mission block, so nothing runs from there), then the thread's
m_IP is pointed at the block and its m_WakeTime set to 0 in the same frame. The thread is
CTheScripts::ScriptsArray[88], 'hotr' (the trigger of a Las Venturas event, waiting in Los Santos; the slot is the
same in every run of the corpus start). Every block ends in a WAIT loop. Parameters are encoded as MAIN.SCM does:
type 01 int32, 04 int8, 05 int16, 06 float, 03 local variable, 09 eight-byte text label.
"""
import math
import pathlib
import struct
import sys

HERE = pathlib.Path(__file__).resolve().parent
PROGRAMS = HERE / "programs"

SCRIPT_SPACE = 0xA49960
FREE_START, FREE_END = 194125, 200000
SLOT = 0xA8B430 + 88 * 0xE0  # CTheScripts::ScriptsArray[88]
SLOT_IP, SLOT_WAKE = 0x14, 0xCC  # CRunningScript::m_IP, m_WakeTime

START = """0 key=space pulse            # logo / intro states 2 and 4 wait for a key
150 key=enter                # main menu: Start Game
200 key=enter                # New Game (loading starts; gameplay from frame 202)
300..1199 cross pulse        # skip the intro cutscene"""
WALK_OUT = "1300..1379 ly=-128           # walk out of the alley to the street"
FRAMES = "Frames as in grove-walk.txt (40 ms of virtual time each)."


def cheat(frame, word):
    """One key line per letter, two frames apart."""
    return [f"{frame + 2 * i:<5}key=std:0x{ord(c):02X}" + (f"{'':14}# {word}" if i == 0 else "")
            for i, c in enumerate(word)]


def suicide(frame):
    return [f"{frame + 2 * i:<5}key=std:0x{ord(c):02X}" + (f"{'':14}# SZCMAWO (suicide: the intro mission fails, no "
                                                             "mission script runs)" if i == 0 else "")
            for i, c in enumerate("SZCMAWO")]


def header(text):
    """`# ` comment lines wrapped at 116 columns."""
    out, line = [], "#"
    for w in text.split():
        if len(line) + 1 + len(w) > 116:
            out.append(line)
            line = "#"
        line += " " + w
    return out + [line]


# --- SCM assembly ---------------------------------------------------------------------------------------------------

class Var:
    """A local variable of the thread."""
    def __init__(self, n):
        self.n = n


class Text:
    """An eight-byte text label (GXT key, cut-scene name, entry-exit name)."""
    def __init__(self, s):
        assert len(s) <= 7
        self.s = s


class Label:
    def __init__(self, name):
        self.name = name


def param(p, out, fix):
    if isinstance(p, Var):
        out += b"\x03" + struct.pack("<H", p.n)
    elif isinstance(p, Text):
        out += b"\x09" + p.s.encode().ljust(8, b"\0")
    elif isinstance(p, Label):
        fix.append((len(out) + 1, p.name))
        out += b"\x01\0\0\0\0"
    elif isinstance(p, float):
        out += b"\x06" + struct.pack("<f", p)
    elif -128 <= p <= 127:
        out += b"\x04" + struct.pack("<b", p)
    elif -32768 <= p <= 32767:
        out += b"\x05" + struct.pack("<h", p)
    else:
        out += b"\x01" + struct.pack("<i", p)


def assemble(prog, off):
    """prog: ("label", NAME) or (OPCODE, PARAM...); the bytes for ScriptSpace + off (labels are ScriptSpace offsets,
    which GOTO / GOTO_IF_FALSE take as absolute addresses when positive)."""
    out, labels, fix = bytearray(), {}, []
    for ins in prog:
        if ins[0] == "label":
            labels[ins[1]] = off + len(out)
            continue
        out += struct.pack("<H", ins[0])
        for p in ins[1:]:
            param(p, out, fix)
    for pos, name in fix:
        out[pos:pos + 4] = struct.pack("<i", labels[name])
    assert off + len(out) <= FREE_END
    return bytes(out)


def pokes(frame, addr, data, comment=""):
    items = [f"poke=0x{addr + i:X}:0x{b:02X}" for i, b in enumerate(data)]
    return [f"{frame} " + " ".join(items[k:k + 16]) + (f"   # {comment}" if comment and k == 0 else "")
            for k in range(0, len(items), 16)]


PLAYER = Var(0)
PARK = [("label", "park"), (0x0001, 10000000), (0x0002, Label("park"))]  # WAIT 10000000, GOTO park


class Blocks:
    def __init__(self):
        self.off = FREE_START
        self.lines = []

    def add(self, frame, name, body, pad, player=True):
        """GET_PLAYER_CHAR 0 -> PLAYER (with `player`), then body, then the WAIT loop; run from `frame` on."""
        code = assemble(([(0x01F5, 0, PLAYER)] if player else []) + body + PARK, self.off)
        self.lines += pokes(frame, SCRIPT_SPACE + self.off, code, f"SCM block '{name}' ({len(code)} bytes)")
        self.lines += pokes(frame, SLOT + SLOT_IP, struct.pack("<I", SCRIPT_SPACE + self.off), f"{name}: m_IP")
        self.lines += pokes(frame, SLOT + SLOT_WAKE, b"\0\0\0\0", "m_WakeTime = 0")
        self.lines += pad
        self.off += len(code)


def load(*models):
    return [(0x0247, m) for m in models] + [(0x038B,)]  # REQUEST_MODEL..., LOAD_ALL_MODELS_NOW


# --- the programs ---------------------------------------------------------------------------------------------------

def cheat_themes():
    out = header("CORPUS-2 cheat-themes corpus program (the cheats no other recording types, and what they switch on): "
                 "the grove-walk start, a walk out of the alley, BAGUVIX (infinite health) and HESOYAM, then weapon set "
                 "3, adrenaline, traffic colours, body shape (fat / muscle / skinny), drive-by aiming, Elvis, gang "
                 "members everywhere, gangs control the streets, slut magnet, skills, stamina and respect, the ped / "
                 "traffic themes (beach party, funhouse, ninja, countryside), storm and sandstorm, then the chaos "
                 "cheats (riot, mayhem, bounty on CJ, rocket-armed peds, everyone armed) left on while CJ runs and "
                 "typed again to switch them off, never-wanted, aggressive drivers, green lights, mega jump (jumps) "
                 "and recruit-anyone. Pad controls (the test setup runs the game in pad mode); cheats typed one key "
                 "per two frames. " + FRAMES)
    out += START.split("\n") + [WALK_OUT]
    f = 1400
    for w in ["BAGUVIX", "HESOYAM", "UZUMYMW", "MUNASEF", "IOWDLAC", "LLQPFBN", "BTCDBCB", "BUFFMEUP", "KVGYZQK",
              "OUIQDMW", "ASBHGRB", "MROEMZH", "ONLYHOMIESALLOWED", "HELLOLADIES", "NATURALTALENT",
              "PROFESSIONALKILLER", "WORSHIPME", "OGXSDAG", "EHIBXQS", "VKYPQCF", "NCSGDAG", "CIKGCGX", "CRAZYTOWN",
              "NINJATOWN", "BMTPWHR", "BIFBUZZ", "AFPHULTL", "MGHXYRM", "CWJXUOC", "AFZLLQLL"]:
        out += cheat(f, w)
        f += 2 * len(w) + 10
    out.append(f"{f}..{f + 99} ly=-128 lx=40      # walk")
    f += 110
    chaos = ["STATEOFEMERGENCY", "AJLOJYQY", "BAGOWPG", "BGLUAWML", "FOOOXFT"]
    for w in chaos:
        out += cheat(f, w)
        f += 2 * len(w) + 10
    out.append(f"{f}..{f + 199} ly=-128 cross pulse   # run through the chaos")
    f += 210
    for w in chaos + ["HESOYAM", "AEZAKMI", "YLTEICZ", "ZEIIVG", "KANGAROO", "SJMAHPE"]:
        out += cheat(f, w)
        f += 2 * len(w) + 10
    out.append(f"{f}..{f + 149} ly=-128 lx=-30  # walk")
    out += [f"{f + 150 + 40 * k} square              # jump (mega jump)" for k in range(4)]
    out.append(f"end {f + 450}")
    return out


def cheat_vehicles():
    out = header("CORPUS-2 cheat-vehicles corpus program (vehicle classes no other recording drives, and the "
                 "replay): the grove-walk start, a walk out of the alley, BAGUVIX (infinite health), HESOYAM and "
                 "AEZAKMI (never wanted), then one block per spawn cheat: the vehicle spawned in front of CJ, entered "
                 "(triangle), driven in a slalom (cross = accelerate, lx = steer, l3 = horn), braked (square) and left "
                 "(triangle): Monster (CMonsterTruck), Tanker, Rhino (fires its cannon, circle), Dozer, Caddy, "
                 "Trashmaster, Romero, Stretch, Hotring A and B, Quad, Hydra and Stuntplane (taxied on the street). "
                 "Then the replay keys: F1 (play the replay buffer), F2 (save it as replay.rep), F3 (play replay.rep "
                 "back). Pad controls (the test setup runs the game in pad mode); cheats typed one key per two "
                 "frames. " + FRAMES)
    out += START.split("\n") + [WALK_OUT]
    f = 1400
    for w in ["BAGUVIX", "HESOYAM", "AEZAKMI"]:
        out += cheat(f, w)
        f += 2 * len(w) + 10
    for i, w in enumerate(["MONSTERMASH", "AMOMHRER", "AIWPRTON", "ITSALLBULL", "RZHSUEW", "UBHYZHQ", "AQTBCODX",
                           "KRIJEBR", "PDNEJOH", "VPJTQWV", "FOURWHEELFUN", "JUMPJET", "FLYINGTOSTUNT"]):
        out += cheat(f, w)
        g = f + 2 * len(w) + 40
        s = 60 if i % 2 else -60
        out += [f"{g} triangle                  # enter", f"{g + 50}..{g + 109} cross lx={s}",
                f"{g + 110}..{g + 119} cross l3", f"{g + 120}..{g + 179} cross lx={-s}"]
        if w == "AIWPRTON":
            out += [f"{g + 130} circle                    # cannon", f"{g + 160} circle"]
        out += [f"{g + 180}..{g + 219} square            # brake", f"{g + 230} triangle                  # leave"]
        f = g + 270
    out += [f"{f} key=f1                   # play the replay buffer", f"{f + 900} key=f2                   # save "
            "replay.rep", f"{f + 1000} key=f3                   # play replay.rep", f"{f + 1900}..{f + 1999} ly=-128",
            f"end {f + 2050}"]
    return out


# entry-exits: name, entrance rectangle centre, z, exit angle (the outward direction)
ENEX = [("CARLS", 2495.3, -1690.75, 14.8, 0), ("CSCHP", 2244.5, -1665.4, 15.5, -3),
        ("BARBERS", 2070.9, -1793.8, 13.7, -90), ("TATTOO", 2068.7, -1779.8, 13.5, -90),
        ("FDPIZA", 2105.3, -1806.5, 13.7, 92), ("GYM1", 2229.65, -1721.6, 13.7, 137)]


def script_world():
    out = header("CORPUS-2 script-world corpus program (boats, trains, the Pay'n'Spray, entry-exits and interiors, "
                 "script fires / blips / stats / prints, gang wars, a kill frenzy, a cut-scene, an RC car): the "
                 "grove-walk start and SZCMAWO (the intro mission fails, so no mission script runs), then after the "
                 "hospital respawn SCM blocks run by harness pokes on one script thread (tools/e2e/gen-programs.py, "
                 "which generates this file): a Speeder off Santa Maria Beach, a mission freight train at Unity "
                 "Station driven by CJ, a car driven into the Idlewood Pay'n'Spray with a wanted star, CJ walked into "
                 "six entry-exits (CJ's house, Binco, barber, tattoo parlour, pizza, gym; each switched on first, as "
                 "the story would; Ammu-Nation is left out: the original hangs in its interior in determinism mode), "
                 "fires, blips, stats, prints, SET_GANG_WARS_ACTIVE, a kill frenzy with an M4 fired at the Grove "
                 "Street peds, the SWEET1A cut-scene (skipped), an RC Bandit. Pad controls; " + FRAMES)
    out += START.split("\n") + suicide(1300)
    b = Blocks()
    b.add(2400, "boat", [(0x03CB, 300.0, -2350.0, 0.0)] + load(452) +
          [(0x00A5, 452, 300.0, -2350.0, 1.0, Var(1)), (0x036A, PLAYER, Var(1))],
          ["2450..2700 cross lx=50", "2700..2850 cross lx=-80", "2850..2899 square"])
    b.add(2950, "train", [(0x03CB, 1700.0, -1953.0, 14.0)] + load(449, 537, 538, 569, 570, 590) +
          [(0x06D8, 10, 1700.0, -1953.0, 14.0, 1, Var(2)), (0x036A, PLAYER, Var(2))],
          ["3000..3300 cross", "3300..3449 square"])
    b.add(3500, "paynspray", [(0x0362, PLAYER, 2095.0, -1831.4, 13.4), (0x03CB, 2090.0, -1831.4, 13.4)] + load(400) +
          [(0x00A5, 400, 2090.0, -1831.4, 13.4, Var(3)), (0x0175, Var(3), 90.0), (0x036A, PLAYER, Var(3)),
           (0x010D, 0, 1)],
          ["3550..3615 cross", "3615..3630 square", "3900..3960 square"])
    f = 4000
    for name, cx, cy, z, a in ENEX:
        r = math.radians(a)
        sx, sy = round(cx - 2.5 * math.sin(r), 2), round(cy + 2.5 * math.cos(r), 2)
        b.add(f, "enex-" + name, [(0x07FB, Text(name), 1), (0x0362, PLAYER, sx, sy, z), (0x03CB, sx, sy, z),
                                  (0x00A1, PLAYER, sx, sy, z - 1.0), (0x0173, PLAYER, float((a + 180) % 360)),
                                  (0x0373,)],
              [f"{f + 30}..{f + 90} ly=-128", f"{f + 250}..{f + 300} ly=-128 lx=40", f"{f + 400}..{f + 470} ly=128"])
        f += 600
    b.add(f, "misc", [(0x0362, PLAYER, 2480.0, -1665.0, 13.4), (0x04BB, 0), (0x0860, PLAYER, 0),
                      (0x01B2, PLAYER, 31, 500), (0x02CF, 2485.0, -1660.0, 13.4, 1, 2, Var(4)),
                      (0x018A, 2490.0, -1670.0, 13.4, Var(5)), (0x0165, Var(5), 2), (0x0629, 68, 500),
                      (0x0623, 225, 10), (0x00BA, Text("CHEAT1"), 2000, 1), (0x01E3, Text("CHEAT1"), 7, 2000, 6),
                      (0x0217, Text("CHEAT1"), 2000, 1), (0x00BB, Text("CHEAT1"), 2000, 1), (0x0879, 1),
                      (0x0001, 3000), (0x08DC, Var(5), 2495.3, -1690.75, 3.0), (0x0164, Var(5)), (0x02D1, Var(4)),
                      (0x01F9, Text("CHEAT1"), 31, 60000, 5, -1, -1, -1, -1, 1)],
          [f"{f + 100}..{f + 400} r1 circle pulse lx=60", f"{f + 400}..{f + 600} r1 circle pulse lx=-60"])
    f += 700
    b.add(f, "cutscene", [(0x02E4, Text("SWEET1A")), ("label", "ld"), (0x0001, 0), (0x00D6, 0), (0x06B9,),
                          (0x004D, Label("ld")), (0x02E7,), ("label", "run"), (0x0001, 0), (0x00D6, 0), (0x02E9,),
                          (0x004D, Label("run")), (0x02EA,)],
          [f"{f + 600}..{f + 700} cross pulse"])
    f += 900
    b.add(f, "rc", [(0x0362, PLAYER, 2480.0, -1665.0, 13.4), (0x03CB, 2480.0, -1665.0, 13.4)] + load(441) +
          [(0x048A, 1), (0x046E, 0, 2480.0, -1658.0, 13.4, 0.0, 441)],
          [f"{f + 50}..{f + 250} cross lx=40", f"{f + 250} triangle"])
    return out + b.lines + [f"end {f + 500}"]


MISSIONS = [(12, "INTRO2"), (13, "SWEET1"), (15, "SWEET3"), (16, "SWEET2"), (17, "SWEET4"), (20, "SWEET7"),
            (21, "CRASH4"), (25, "RYDER3"), (26, "RYDER2"), (28, "SMOKE2"), (119, "BOAT"), (71, "DSKOOL")]


def missions():
    out = header("CORPUS-2 missions corpus program (mission scripts, their cut-scenes, peds, cars and AI): the "
                 "grove-walk start and SZCMAWO (the intro mission fails), then after the hospital respawn one SCM "
                 "block per mission, run by harness pokes on one script thread (tools/e2e/gen-programs.py, which "
                 "generates this file): FAIL_CURRENT_MISSION (ends the previous one), WAIT 2000, "
                 "LOAD_AND_LAUNCH_MISSION_INTERNAL N. Each mission's opening cut-scene is skipped (cross pulsed), CJ "
                 "walks and sprints for a while, then the next block fails the mission. The missions, by MAIN.SCM "
                 "index: " + ", ".join(f"{i} {n}" for i, n in MISSIONS) + ". Pad controls; " + FRAMES)
    out += START.split("\n") + suicide(1300)
    b = Blocks()
    f = 2400
    for idx, name in MISSIONS:
        b.add(f, name, [(0x045C,), (0x0001, 2000), (0x0417, idx)],
              [f"{f + 150}..{f + 600} cross pulse", f"{f + 650}..{f + 800} ly=-128",
               f"{f + 800}..{f + 900} ly=-128 lx=60 cross", f"{f + 950} triangle"], player=False)
        f += 1200
    return out + b.lines + [f"end {f + 300}"]


MISSIONS_2 = [(18, "HOODS5"), (22, "CRASH1"), (23, "DRUGS3"), (29, "SMOKE3"), (30, "DRUGS1"), (31, "MUSIC1"),
              (36, "CESAR1"), (40, "CATALIN"), (49, "GARAG1"), (53, "WUZI1"), (84, "CASINO1"), (106, "GROVE1")]
MISSIONS_3 = [(19, "SWEET6"), (27, "TWAR7"), (32, "MUSIC2"), (33, "MUSIC3"), (37, "DRUGS4"), (41, "CAT1"),
              (46, "TRUTH1"), (50, "DECON"), (56, "WUZI2"), (65, "DRIV2"), (72, "ZERO1"), (75, "TORENO1")]


def more_missions(name, missions):
    out = header(f"CORPUS-2 {name} corpus program (more mission scripts, in Los Santos, the countryside, San "
                 "Fierro and Las Venturas): as missions.txt (the grove-walk start, SZCMAWO, then one SCM block per "
                 "mission: FAIL_CURRENT_MISSION, WAIT 2000, LOAD_AND_LAUNCH_MISSION_INTERNAL N, the cut-scene "
                 "skipped, CJ walking and sprinting), generated by tools/e2e/gen-programs.py. The missions, by "
                 "MAIN.SCM index: " + ", ".join(f"{i} {n}" for i, n in missions) + ". Pad controls; " + FRAMES)
    out += START.split("\n") + suicide(1300)
    b = Blocks()
    f = 2400
    for idx, mname in missions:
        b.add(f, mname, [(0x045C,), (0x0001, 2000), (0x0417, idx)],
              [f"{f + 150}..{f + 600} cross pulse", f"{f + 650}..{f + 800} ly=-128",
               f"{f + 800}..{f + 900} ly=-128 lx=60 cross", f"{f + 950} triangle"], player=False)
        f += 1200
    return out + b.lines + [f"end {f + 300}"]


# side jobs: MAIN.SCM index, name, the vehicle model CJ is put in first
SIDE_JOBS = [(121, "TAXIODD", 420), (122, "AMBULAN", 416), (123, "FIRETRU", 407), (124, "COPCAR", 596),
             (125, "BURGJB", 448), (131, "BCOUR", 481), (127, "PIMP", 575)]


def side_jobs():
    out = header("CORPUS-2 side-jobs corpus program (the vehicle sub-missions: taxi, paramedic, firefighter, "
                 "vigilante, pizza boy, bike courier, pimping): the grove-walk start and SZCMAWO, then one SCM block "
                 "per job on one script thread (tools/e2e/gen-programs.py, which generates this file): "
                 "FAIL_CURRENT_MISSION, CJ moved to Grove Street, the job's vehicle created there and CJ put in it, "
                 "WAIT 1000, LOAD_AND_LAUNCH_MISSION_INTERNAL N; then driven in a slalom (cross = accelerate, lx = "
                 "steer) and braked. The jobs, by MAIN.SCM index: " +
                 ", ".join(f"{i} {n}" for i, n, _ in SIDE_JOBS) + ". Pad controls; " + FRAMES)
    out += START.split("\n") + suicide(1300)
    b = Blocks()
    f = 2400
    for i, (idx, name, model) in enumerate(SIDE_JOBS):
        car = Var(1 + i)
        b.add(f, name, [(0x045C,), (0x0362, PLAYER, 2480.0, -1665.0, 13.4), (0x03CB, 2480.0, -1665.0, 13.4)] +
              load(model) + [(0x00A5, model, 2475.0, -1665.0, 13.4, car), (0x0175, car, 90.0),
                             (0x036A, PLAYER, car), (0x0001, 1000), (0x0417, idx)],
              [f"{f + 100}..{f + 400} cross lx=40", f"{f + 400}..{f + 700} cross lx=-40",
               f"{f + 700}..{f + 760} square"])
        f += 900
    return out + b.lines + [f"end {f + 300}"]


def main():
    check = "--check" in sys.argv[1:]
    bad = 0
    for name, gen in (("cheat-themes", cheat_themes), ("cheat-vehicles", cheat_vehicles),
                      ("script-world", script_world), ("missions", missions), ("missions-2", lambda: more_missions("missions-2", MISSIONS_2)),
                      ("missions-3", lambda: more_missions("missions-3", MISSIONS_3)),
                      ("side-jobs", side_jobs)):
        text = "\n".join(gen()) + "\n"
        p = PROGRAMS / f"{name}.txt"
        if check:
            if not p.exists() or p.read_text() != text:
                print(f"gen-programs: {p} is not what tools/e2e/gen-programs.py generates")
                bad = 1
        else:
            p.write_text(text)
    return bad


if __name__ == "__main__":
    sys.exit(main())
