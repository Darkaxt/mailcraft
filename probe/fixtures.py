"""Probe only: one small file for each runtime."""
import importlib.util, pathlib, struct, sys
out = pathlib.Path(sys.argv[1]); out.mkdir(parents=True, exist_ok=True)
import docx, openpyxl, pptx
from PIL import Image, ImageDraw, ImageFont
d = docx.Document(); d.add_heading("NativeWordAmber742", 1); d.add_paragraph("Café Καλημέρα"); d.save(out / "a.docx")
w = openpyxl.Workbook(); w.active["A1"] = "NativeGridTopaz318 Café Καλημέρα"; w.active["A2"] = "=SUM(13,29)"; w.save(out / "a.xlsx")
p = pptx.Presentation(); s = p.slides.add_slide(p.slide_layouts[5]); s.shapes.title.text = "NativeDeckJasper564 Café Καλημέρα"; p.save(out / "a.pptx")
spec = importlib.util.spec_from_file_location("pf", "native/craft-content/prepare-fixtures.py")
pf = importlib.util.module_from_spec(spec); spec.loader.exec_module(pf); (out / "a.pdf").write_bytes(pf.pdf())
(out / "a.svg").write_text('<svg xmlns="http://www.w3.org/2000/svg" width="600" height="220" viewBox="0 0 600 220"><rect x="10" y="10" width="580" height="200" fill="none" stroke="black"/><text x="40" y="120" font-size="36">NativeVectorOpal951</text></svg>', "utf-8")
W, H = 64, 32
(out / "a.psd").write_bytes(b"8BPS" + struct.pack(">H6xHIIHH", 1, 3, H, W, 8, 3) + struct.pack(">III", 0, 0, 0) + struct.pack(">H", 0) + bytes([200]) * W * H + bytes([80]) * W * H + bytes([40]) * W * H)
im = Image.new("RGB", (1500, 410), "white"); g = ImageDraw.Draw(im); f = ImageFont.truetype("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", 58)
for i, t in enumerate(("LOCAL OCR AMBER 742", "Factura española café Málaga", "ΔΟΚΙΜΗ ΚΕΙΜΕΝΟΥ")): g.text((45, 35 + i * 115), t, font=f, fill="black")
im.save(out / "ocr.png")
