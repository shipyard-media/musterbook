#!/usr/bin/env python3
"""Regenerate the README screenshots in docs/images from real musterbook output.

Usage: python3 scripts/readme-shots.py [--bin PATH] [--out DIR]

What it does:
  1. Builds the release binary (cargo build --release --locked) unless --bin is given.
  2. Makes a throwaway HOME and MUSTERBOOK_HOME, seeds the store from fixtures/valid,
     and runs the real commands, capturing stdout and stderr.
  3. Adds light syntax colour for presentation only (no text is changed), and renders
     each capture as a dark macOS-style terminal window with headless Chrome at 2x.

Requirements: Python 3.9+, Google Chrome (or Chromium), ImageMagick (magick).
First run: downloads JetBrains Mono 2.304 (a zip from github.com/JetBrains/JetBrainsMono)
and writes it to ~/.cache/musterbook-readme-shots/ ($XDG_CACHE_HOME when set), checked by
SHA-256. Later runs reuse it. Delete that folder to remove it.

Paths: output is shown relative to the throwaway HOME as "~", so no real home path
appears. The MCP call passes "repo": "all" so the result does not echo the folder the
server was started in. The doctor demo builds its fake GitHub token at run time from
two parts, so no key-shaped string is stored in the repo, and the token is shortened
to "ghp_…" on the displayed command line.
"""
import argparse, hashlib, html, json, os, platform, re, shutil, subprocess, sys, tempfile, textwrap, urllib.request, zipfile

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
FONT_URL = "https://github.com/JetBrains/JetBrainsMono/releases/download/v2.304/JetBrainsMono-2.304.zip"
FONT_SHA256 = "6f6376c6ed2960ea8a963cd7387ec9d76e3f629125bc33d1fdcd7eb7012f7bbf"

# ---------------------------------------------------------------- fonts / tools

def font_dir():
    cache = os.environ.get("XDG_CACHE_HOME") or os.path.join(os.path.expanduser("~"), ".cache")
    d = os.path.join(cache, "musterbook-readme-shots", "jetbrains-mono-2.304")
    ttf = os.path.join(d, "fonts", "ttf")
    if not os.path.exists(os.path.join(ttf, "JetBrainsMono-Regular.ttf")):
        os.makedirs(d, exist_ok=True)
        z = os.path.join(d, "jbm.zip")
        urllib.request.urlretrieve(FONT_URL, z)
        got = hashlib.sha256(open(z, "rb").read()).hexdigest()
        if got != FONT_SHA256:
            raise SystemExit(f"JetBrains Mono download checksum mismatch: {got}")
        with zipfile.ZipFile(z) as zf:
            zf.extractall(d)
    return ttf

def chrome():
    for c in [os.environ.get("CHROME"),
              "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
              "/Applications/Chromium.app/Contents/MacOS/Chromium",
              shutil.which("google-chrome"), shutil.which("chromium"), shutil.which("chromium-browser")]:
        if c and os.path.exists(c):
            return c
    raise SystemExit("Google Chrome or Chromium not found (set CHROME)")

# ---------------------------------------------------------------- colouring

R = "\x1b[0m"
def c(code, s): return f"\x1b[{code}m{s}{R}"

FG = "38;2;214;222;235"      # body text
DIM = "38;2;110;122;145"     # comments / metadata
PROMPT = "38;2;126;231;196"  # prompt glyph
CMD = "1;38;2;240;244;250"   # command text
PATH = "38;2;130;190;255"    # file paths
KEY = "38;2;196;160;255"     # front matter keys
STR = "38;2;240;200;130"     # strings
HIT = "1;38;2;255;214;102"   # search hit markers
ERR = "1;38;2;255;112;122"
WARN = "1;38;2;255;190;92"
OK = "1;38;2;126;231;196"
KIND = "38;2;150;170;200"
HEAD = "1;38;2;130;190;255"

def prompt(line):
    m = re.match(r"^\$ (.*?)(\s{2,}#.*)?$", line)
    cmd, comment = m.group(1), m.group(2) or ""
    s = c(PROMPT, "❯") + " " + c(CMD, cmd)
    if comment:
        s += "   " + c(DIM, comment.strip())
    return s

def front_matter_line(line):
    m = re.match(r"^([A-Za-z_][\w-]*):(\s*)(.*)$", line)
    if not m:
        return c(FG, line)
    k, sp, v = m.groups()
    return c(KEY, k + ":") + sp + c(FG, v)

def hits(line):
    return re.sub(r"\[([^\[\]]+)\]", lambda m: c(HIT, "[" + m.group(1) + "]"), c(FG, line))

def json_line(line):
    def rep(m):
        tok = m.group(0)
        if tok.startswith('"'):
            if line[m.end():].lstrip().startswith(":"):
                return c(KEY, tok)
            if re.search(r"\.md\"$", tok) or tok.startswith('"memory/'):
                return c(PATH, tok)
            return c(STR, tok)
        if tok in ("true", "false", "null"):
            return c(KIND, tok)
        return c("38;2;150;214;255", tok)
    return re.sub(r'"(?:\\.|[^"\\])*"|-?\b\d+(?:\.\d+)?\b|\btrue\b|\bfalse\b|\bnull\b', rep, line)

def colorize(text, mode):
    lines = text.rstrip("\n").split("\n")
    out, in_fm, fm_seen = [], False, 0
    for line in lines:
        if line.startswith("$ "):
            out.append(prompt(line)); in_fm, fm_seen = False, 0; continue
        if mode == "mcp":
            if line.startswith("→") or line.startswith("←"):
                arrow = line[0]
                col = "38;2;130;190;255" if arrow == "→" else "38;2;126;231;196"
                out.append(c("1;" + col, arrow) + c("38;2;150;162;184", line[1:])); continue
            out.append(json_line(line)); continue
        if mode == "show":
            if line == "---":
                fm_seen += 1
                in_fm = fm_seen == 1
                out.append(c(DIM, line)); continue
            if in_fm:
                out.append(front_matter_line(line)); continue
            if line.startswith("-- "):
                out.append(c(DIM, line)); continue
            if line.startswith("#"):
                out.append(c(HEAD, line)); continue
            out.append(c(FG, line)); continue
        if mode == "doctor":
            m = re.match(r"^(error|warn |info )(\s+)(\S+)(\s+)(\S+)(\s+)(.*)$", line)
            if m:
                sev = m.group(1)
                col = {"error": ERR, "warn ": WARN}.get(sev, KIND)
                out.append(c(col, sev) + m.group(2) + c(KIND, m.group(3)) + m.group(4) + c(PATH, m.group(5)) + m.group(6) + c(FG, m.group(7))); continue
            if re.match(r"^\d+ finding\(s\), \d+ error\(s\)$", line):
                out.append(c(ERR if not line.endswith(", 0 error(s)") else OK, line)); continue
            if line.startswith("musterbook: refused"):
                out.append(c(ERR, "musterbook: refused:") + c(FG, line[len("musterbook: refused:"):])); continue
        if mode == "search":
            m = re.match(r"^(\S+\.md)( \[[a-z]+\])?(  .*)$", line)
            if m and not line.startswith(" "):
                out.append(c(PATH, m.group(1)) + (c(KIND, m.group(2)) if m.group(2) else "") + c(CMD, m.group(3))); continue
            if line.startswith("    "):
                out.append(hits(line)); continue
        if mode == "init":
            m = re.match(r"^(root|cache|extra)(\s+)(.*)$", line)
            if m:
                out.append(c(KEY, m.group(1)) + m.group(2) + c(PATH, m.group(3))); continue
            if line.startswith("initialised "):
                out.append(c(OK, "✓") + " " + c(FG, "initialised ") + c(PATH, line[len("initialised "):])); continue
        out.append(c(FG, line))
    return "\n".join(out) + "\n"

# ---------------------------------------------------------------- rendering

def ansi_to_html(text):
    out, cur, bold, dim = [], {}, False, False
    parts = re.split(r"\x1b\[([0-9;]*)m", text)
    def style():
        st = []
        if "color" in cur: st.append(f"color:{cur['color']}")
        if bold: st.append("font-weight:700")
        if dim: st.append("opacity:.75")
        return ";".join(st)
    for i, p in enumerate(parts):
        if i % 2 == 1:
            codes = [int(x) if x else 0 for x in p.split(";")]
            j = 0
            while j < len(codes):
                k = codes[j]
                if k == 0: cur, bold, dim = {}, False, False
                elif k == 1: bold = True
                elif k == 2: dim = True
                elif k == 22: bold = dim = False
                elif k == 38 and j + 1 < len(codes) and codes[j + 1] == 2:
                    cur["color"] = "rgb(%d,%d,%d)" % tuple(codes[j + 2:j + 5]); j += 4
                elif k == 39: cur.pop("color", None)
                j += 1
            continue
        if p:
            st = style()
            esc = html.escape(p)
            out.append(f'<span style="{st}">{esc}</span>' if st else esc)
    return "".join(out)

def page(panes, title, fonts):
    cols = []
    for label, text in panes:
        lab = f'<div class="label">{html.escape(label)}</div>' if label else ""
        cols.append(f'<div class="pane">{lab}<pre>{ansi_to_html(text)}</pre></div>')
    body = '<div class="cols">' + '<div class="sep"></div>'.join(cols) + "</div>"
    f = lambda n: "file://" + os.path.join(fonts, n)
    # Window chrome: one full hairline border around the rounded window. The title bar's
    # divider is a full-width bottom edge on a square element, not a one-sided border on a
    # rounded one.
    return f"""<!doctype html><html><head><meta charset="utf-8"><style>
@font-face {{ font-family: 'JetBrains Mono'; src: url('{f("JetBrainsMono-Regular.ttf")}'); font-weight: 400; }}
@font-face {{ font-family: 'JetBrains Mono'; src: url('{f("JetBrainsMono-Medium.ttf")}'); font-weight: 500; }}
@font-face {{ font-family: 'JetBrains Mono'; src: url('{f("JetBrainsMono-Bold.ttf")}'); font-weight: 700; }}
html, body {{ margin: 0; background: transparent; }}
.stage {{ display: inline-block; padding: 56px; background: linear-gradient(145deg, #1d2740 0%, #141a2b 45%, #0d111b 100%); }}
.win {{ border-radius: 14px; border: 1px solid rgba(255,255,255,0.10); background: #11151f;
  box-shadow: 0 30px 60px -12px rgba(0,0,0,0.65), 0 12px 24px -8px rgba(0,0,0,0.45); overflow: hidden; }}
.bar {{ position: relative; height: 40px; background: #181d29; border-bottom: 1px solid rgba(255,255,255,0.06); }}
.lights {{ position: absolute; left: 16px; top: 14px; display: flex; gap: 8px; }}
.lights i {{ width: 12px; height: 12px; border-radius: 50%; display: block; }}
.title {{ text-align: center; line-height: 40px; font: 500 12.5px 'JetBrains Mono', monospace; color: #8a94a8; letter-spacing: .2px; }}
.cols {{ display: flex; }}
.pane {{ padding: 22px 28px 26px; }}
.sep {{ width: 1px; background: rgba(255,255,255,0.08); margin: 18px 0; }}
.label {{ font: 700 11px 'JetBrains Mono', monospace; letter-spacing: 1.2px; text-transform: uppercase; color: #6e7a91; margin: 0 0 12px; }}
pre {{ margin: 0; font: 400 14px/1.6 'JetBrains Mono', monospace; color: #d6deeb; white-space: pre; tab-size: 4; }}
</style></head><body><div class="stage"><div class="win">
<div class="bar"><div class="lights"><i style="background:#ff5f57"></i><i style="background:#febc2e"></i><i style="background:#28c840"></i></div>
<div class="title">{html.escape(title)}</div></div>
{body}
</div></div></body></html>"""

def render(out_png, title, panes, fonts, workdir):
    base = os.path.join(workdir, os.path.basename(out_png)[:-4])
    with open(base + ".html", "w") as fh:
        fh.write(page(panes, title, fonts))
    full = base + ".full.png"
    subprocess.run([chrome(), "--headless=new", "--disable-gpu", "--hide-scrollbars",
                    "--force-device-scale-factor=2", "--default-background-color=00000000",
                    "--window-size=4000,3000", f"--screenshot={full}", "file://" + base + ".html"],
                   check=True, capture_output=True)
    # Crop away the unused black canvas to the right and below the stage.
    crop_black(full, out_png)
    os.remove(full)

def crop_black(src, dst):
    """Crop to the stage, which starts at (0,0); everything outside it is black."""
    w, h = map(int, subprocess.run(["magick", "identify", "-format", "%w %h", src],
                                  check=True, capture_output=True, text=True).stdout.split())
    # Bounding box of non-black pixels.
    # -alpha off: the window's drop shadow fades out with partial alpha over black, and
    # those faint pixels would otherwise keep a dark band below and right of the stage.
    bbox = subprocess.run(["magick", src, "-alpha", "off", "-fuzz", "0%", "-trim", "-format", "%@", "info:"],
                          check=True, capture_output=True, text=True).stdout.strip()
    m = re.match(r"(\d+)x(\d+)\+(-?\d+)\+(-?\d+)", bbox)
    bw, bh, bx, by = map(int, m.groups())
    subprocess.run(["magick", src, "-crop", f"{bx + bw}x{by + bh}+0+0", "+repage",
                    "-strip", "-define", "png:color-type=2", dst], check=True)

# ---------------------------------------------------------------- capture

class Env:
    def __init__(self, binary, work):
        self.bin = binary
        self.work = work
        self.home = os.path.join(work, "home")
        self.store = os.path.join(self.home, "Musterbook")
        os.makedirs(self.home, exist_ok=True)
        self.real_home = os.path.realpath(self.home)

    def display(self, s):
        for h in sorted({self.home, self.real_home}, key=len, reverse=True):
            s = s.replace(h, "~")
        return s

    def run(self, args, root=None, cwd=None, stdin=None):
        env = dict(os.environ, HOME=self.home, MUSTERBOOK_HOME=self.store, NO_COLOR="1")
        for k in ("MUSTERBOOK_CACHE", "MUSTERBOOK_EXTRA_ROOTS", "XDG_CACHE_HOME"):
            env.pop(k, None)
        cmd = [self.bin] + (["--root", root] if root else []) + args
        p = subprocess.run(cmd, cwd=cwd or self.work, env=env, input=stdin,
                           stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        return p.stdout, p.returncode

    def session(self, shown, args, root=None):
        out, _ = self.run(args, root=root)
        return self.display(f"$ {shown}\n{out.rstrip()}\n")

def mcp_session(envx, cwd):
    env = dict(os.environ, HOME=envx.home, MUSTERBOOK_HOME=envx.store, NO_COLOR="1")
    p = subprocess.Popen([envx.bin, "mcp", "--no-watch"], cwd=cwd, env=env, text=True,
                         stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    left, right = ["$ musterbook mcp"], []

    def fold(resp):
        r = resp.get("result", {})
        for item in r.get("content", []) if isinstance(r, dict) else []:
            if item.get("type") == "text":
                try:
                    item["text"] = json.loads(item["text"])
                except Exception:
                    pass
        text = json.dumps(resp, indent=2, ensure_ascii=False)
        lines = text.split("\n")
        start = next((i for i, l in enumerate(lines) if l.strip().startswith('"structuredContent"')), None)
        if start is not None:
            depth = 0
            for j in range(start, len(lines)):
                depth += lines[j].count("{") - lines[j].count("}")
                if depth == 0 and j > start:
                    indent = lines[start][:len(lines[start]) - len(lines[start].lstrip())]
                    lines[start:j + 1] = [indent + '"structuredContent": { "…": "same data as content[0].text" }']
                    break
        outl = []
        for l in lines:
            if len(l) <= 78:
                outl.append(l); continue
            ind = len(l) - len(l.lstrip())
            outl.extend(textwrap.wrap(l, width=78, subsequent_indent=" " * (ind + 2),
                                      break_long_words=False, break_on_hyphens=False))
        return "\n".join(outl)

    def send(msg, label, pane):
        p.stdin.write(json.dumps(msg, separators=(",", ":")) + "\n"); p.stdin.flush()
        pane.append(f"→ {label}")
        pane.append(json.dumps(msg, indent=2))
        if "id" in msg:
            resp = json.loads(p.stdout.readline())
            pane.append(f"← {label.split()[0]} result")
            pane.append(fold(resp))
        pane.append("")

    send({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-06-18", "capabilities": {},
        "clientInfo": {"name": "example-client", "version": "1.0.0"}}}, "initialize", left)
    send({"jsonrpc": "2.0", "method": "notifications/initialized"}, "notifications/initialized", left)
    send({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {
        "name": "memory.search",
        "arguments": {"query": "release notes", "scope": "all", "limit": 3, "repo": "all"}}},
        "tools/call memory.search", right)
    p.stdin.close(); p.wait()
    return "\n".join(left).rstrip() + "\n", "\n".join(right).strip("\n") + "\n"

def copytree(src, dst):
    for root, dirs, files in os.walk(src):
        rel = os.path.relpath(root, src)
        os.makedirs(os.path.join(dst, rel), exist_ok=True)
        for f in files:
            shutil.copy2(os.path.join(root, f), os.path.join(dst, rel, f))

def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--bin", help="musterbook binary (default: build target/release/musterbook)")
    ap.add_argument("--out", default=os.path.join(REPO, "docs", "images"))
    a = ap.parse_args()
    binary = a.bin
    if not binary:
        subprocess.run(["cargo", "build", "--release", "--locked"], cwd=REPO, check=True)
        binary = os.path.join(REPO, "target", "release", "musterbook")
    binary = os.path.abspath(binary)
    fonts = font_dir()
    os.makedirs(a.out, exist_ok=True)

    work = tempfile.mkdtemp(prefix="musterbook-shots-")
    try:
        e = Env(binary, work)
        shots = {}

        # init-paths: a fresh store.
        init_txt = e.session("musterbook init", ["init"]) + "\n" + e.session("musterbook paths", ["paths"])
        shots["init-paths"] = ("musterbook — ~/Musterbook", [("", colorize(init_txt, "init"))])

        # Seed from the repo's valid fixtures.
        copytree(os.path.join(REPO, "fixtures", "valid"), e.store)
        e.run(["reindex"])

        shots["search"] = ("musterbook — search", [("", colorize(
            e.session('musterbook search "release notes" --scope all', ["search", "release notes", "--scope", "all"]), "search"))])

        shots["show"] = ("musterbook — show", [("", colorize(
            e.session("musterbook show memory/projects/hashmark-front-matter.md",
                      ["show", "memory/projects/hashmark-front-matter.md"]), "show"))])

        skill_path = os.path.join(e.store, "skills", "release-notes", "SKILL.md")
        left = "$ cat ~/Musterbook/skills/release-notes/SKILL.md\n" + open(skill_path).read()
        right = e.session("musterbook show release-notes", ["show", "release-notes"])
        shots["skill-file"] = ("skills/release-notes/SKILL.md", [
            ("The file on disk", colorize(left, "show")),
            ("musterbook show release-notes", colorize(right, "show"))])

        # doctor: valid fixtures plus three broken files, in a separate root.
        d = os.path.join(work, "doctor-root")
        copytree(os.path.join(REPO, "fixtures", "valid"), d)
        fake_token = "gh" + "p_" + "Zx9Qw8Er7Ty6Ui5Op4As3Df2Gh1Jk0Lm9Nb8"
        os.makedirs(os.path.join(d, "skills", "bad-skill"), exist_ok=True)
        # Give it its own id so doctor reports only the bad kind, not a duplicate id.
        bad = open(os.path.join(REPO, "fixtures", "invalid", "memory-bad-kind.md")).read()
        assert "id: mem_01JF8Q2K000000000000000000" in bad
        with open(os.path.join(d, "memory", "opinions.md"), "w") as fh:
            fh.write(bad.replace("id: mem_01JF8Q2K000000000000000000", "id: mem_01JF8Q0P1N0000000000000000"))
        shutil.copy2(os.path.join(REPO, "fixtures", "invalid", "skill-bad-approval.md"), os.path.join(d, "skills", "bad-skill", "SKILL.md"))
        with open(os.path.join(d, "memory", "deploy-notes.md"), "w") as fh:
            fh.write("---\ntitle: Deploy notes\nkind: fact\nsource: user\ncreated: 2026-12-10T09:00:00-08:00\n"
                     "updated: 2026-12-10T09:00:00-08:00\nid: mem_01JF8QDEP10000000000000000\nschema: 1\n---\n"
                     f"The staging deploy uses GITHUB_TOKEN={fake_token} for pushes.\n")
        doc = e.session("musterbook doctor", ["doctor"], root=d) + "\n"
        body = f"The deploy token is {fake_token}"
        out, rc = e.run(["add", "memory", "CI token", "--body", body], root=d)
        doc += e.display('$ musterbook add memory "CI token" --body "The deploy token is ghp_…"\n' + out.rstrip() + "\n")
        if "refused" not in out:
            raise SystemExit("expected the write containing a token to be refused:\n" + out)
        shots["doctor"] = ("musterbook — doctor", [("", colorize(doc, "doctor"))])

        ml, mr = mcp_session(e, work)
        shots["mcp-session"] = ("musterbook mcp — JSON-RPC over stdio", [
            ("initialize", colorize(ml, "mcp")),
            ("tools/call · memory.search", colorize(mr, "mcp"))])

        for name, (title, panes) in shots.items():
            text = "".join(t for _, t in panes)
            plain = re.sub(r"\x1b\[[0-9;]*m", "", text)
            for bad in ("almanac", "logbook", "skipper", "/Users/", "toddw"):
                if bad.lower() in plain.lower() and bad != "/Users/":
                    raise SystemExit(f"{name}: unexpected {bad!r} in capture:\n{plain}")
            if re.search(r"/Users/(?!you\b)", plain) or "/home/" in plain or work in plain:
                raise SystemExit(f"{name}: a local path leaked into the capture:\n{plain}")
            render(os.path.join(a.out, name + ".png"), title, panes, fonts, work)
            print("wrote", os.path.join(a.out, name + ".png"))
            with open(os.path.join(work, name + ".txt"), "w") as fh:
                fh.write(plain)
        if os.environ.get("KEEP_CAPTURES"):
            keep = os.path.abspath(os.environ["KEEP_CAPTURES"])
            os.makedirs(keep, exist_ok=True)
            for name in shots:
                shutil.copy2(os.path.join(work, name + ".txt"), keep)
    finally:
        if not os.environ.get("KEEP_WORK"):
            shutil.rmtree(work, ignore_errors=True)

if __name__ == "__main__":
    main()
