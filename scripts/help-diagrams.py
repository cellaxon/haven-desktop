"""도움말의 개념 그림(assets/help/diagrams/*.mmd → assets/help/shots/<이름>.png)을 다시 만든다.

쓰는 법: python scripts/help-diagrams.py

Windows에 들어 있는 Microsoft Edge를 화면 없이(headless) 띄워, Mermaid(cdn.jsdelivr.net에서
버전을 고정해 읽는다)로 그린 화면을 PNG로 찍고 여백을 잘라 낸다. 그림 원본은 .mmd 파일이고,
고치면 이 스크립트를 다시 돌려 PNG도 함께 커밋한다. Pillow가 필요하다.
"""

import html
import json
import pathlib
import subprocess
import sys
import time

from PIL import Image, ImageChops

ROOT = pathlib.Path(__file__).resolve().parent.parent
SOURCES = ROOT / "assets" / "help" / "diagrams"
OUT = ROOT / "assets" / "help" / "shots"
EDGE = pathlib.Path(r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe")
MERMAID = "https://cdn.jsdelivr.net/npm/mermaid@11.4.1/dist/mermaid.min.js"
SCALE = 1.5

PAGE = """<!doctype html><html><head><meta charset="utf-8">
<style>body{margin:0;background:#fff} #d{display:inline-block;padding:16px}</style>
<script src="%(mermaid)s"></script></head><body><div id="d"></div><script>
mermaid.initialize({startOnLoad:false, theme:"base", flowchart:{htmlLabels:false, curve:"basis"},
  themeVariables:{fontFamily:"Malgun Gothic, Segoe UI, sans-serif", fontSize:"16px",
  primaryColor:"#E0F2FE", primaryBorderColor:"#0369A1", primaryTextColor:"#0B1120",
  lineColor:"#526079", secondaryColor:"#CCFBF1", tertiaryColor:"#F1F5F9"}});
mermaid.render("g", %(source)s).then(r => {
  const d = document.getElementById("d"); d.innerHTML = r.svg;
  // Mermaid는 폭을 100%%로 두어 감싼 상자에 맞춰 줄어든다. 원래 크기로 고정한다.
  const svg = d.querySelector("svg"); const vb = svg.viewBox.baseVal;
  svg.style.maxWidth = "none"; svg.setAttribute("width", vb.width); svg.setAttribute("height", vb.height);
});
</script></body></html>"""


def render(name: str, source: str, work: pathlib.Path) -> None:
    page = work / f"{name}.html"
    page.write_text(PAGE % {"mermaid": html.escape(MERMAID), "source": json.dumps(source)}, encoding="utf-8")
    shot = work / f"{name}.png"
    shot.unlink(missing_ok=True)
    subprocess.run(
        # 따로 띄운다: 사용자가 쓰는 Edge가 떠 있으면 요청이 그쪽으로 넘어가 그림을 남기지 않는다.
        [str(EDGE), "--headless=new", "--disable-gpu", "--hide-scrollbars", "--no-first-run",
         f"--user-data-dir={work / ('edge-' + name)}",
         f"--force-device-scale-factor={SCALE}", "--window-size=1600,1000",
         "--virtual-time-budget=8000", f"--screenshot={shot}", page.as_uri()],
        check=True, capture_output=True, timeout=120,
    )
    # msedge.exe는 바로 끝나고 그림은 뒤에서 저장된다. 생기고 크기가 멈출 때까지 기다린다.
    last = -1
    for _ in range(120):
        time.sleep(0.5)
        if shot.exists() and shot.stat().st_size == last and last > 0:
            break
        last = shot.stat().st_size if shot.exists() else -1
    else:
        raise SystemExit(f"{name}: Edge가 그림을 만들지 않았습니다")
    image = Image.open(shot).convert("RGB")
    # 흰 여백을 잘라 내고 가장자리를 조금 남긴다.
    box = ImageChops.difference(image, Image.new("RGB", image.size, "white")).getbbox()
    if box is None:
        raise SystemExit(f"{name}: 그림이 비었습니다(Mermaid를 읽지 못했을 수 있습니다)")
    pad = int(16 * SCALE)
    box = (max(box[0] - pad, 0), max(box[1] - pad, 0),
           min(box[2] + pad, image.width), min(box[3] + pad, image.height))
    out = OUT / f"{name}.png"
    image.crop(box).save(out, optimize=True)
    print(f"{out.relative_to(ROOT)} {image.crop(box).size}")


def main() -> None:
    if not EDGE.exists():
        sys.exit(f"Edge가 없습니다: {EDGE}")
    # 작업 폴더는 저장소의 target 아래에 둔다(Store판 Python은 %TEMP%를 따로 보아 Edge가 쓴 파일을
    # 못 찾는다).
    work = ROOT / "target" / "help-diagrams"
    work.mkdir(parents=True, exist_ok=True)
    for source in sorted(SOURCES.glob("*.mmd")):
        render(source.stem, source.read_text(encoding="utf-8"), work)


if __name__ == "__main__":
    main()
