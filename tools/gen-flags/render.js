// One-off asset renderer: flag-icons SVG 4x3 -> 64x48 PNG for MyKeySwitch.
// Usage: node render.js <path-to-flag-icons>/flags/4x3 <output-dir>
const fs = require("fs");
const path = require("path");
const { Resvg } = require("@resvg/resvg-js");

const srcDir = process.argv[2];
const outDir = process.argv[3];
if (!srcDir || !outDir) {
  console.error("usage: node render.js <4x3-svg-dir> <output-dir>");
  process.exit(2);
}
fs.mkdirSync(outDir, { recursive: true });

function render(svg, width, height) {
  const resvg = new Resvg(svg, {
    fitTo: { mode: "width", value: width },
  });
  const rendered = resvg.render();
  const png = rendered.asPng();
  return { png, width: rendered.width, height: rendered.height };
}

let count = 0;
for (const file of fs.readdirSync(srcDir)) {
  if (!file.endsWith(".svg")) continue;
  const code = path.basename(file, ".svg").toLowerCase();
  if (!/^[a-z0-9-]+$/.test(code)) continue;
  const svg = fs.readFileSync(path.join(srcDir, file), "utf8");
  const out = render(svg, 64, 48);
  fs.writeFileSync(path.join(outDir, `${code}.png`), out.png);
  count += 1;
}

const globe = `<svg xmlns="http://www.w3.org/2000/svg" width="64" height="48" viewBox="0 0 64 48">
  <circle cx="32" cy="23" r="17" fill="#e8eef8"/>
  <circle cx="32" cy="23" r="16" fill="none" stroke="#7d93b8" stroke-width="1.5"/>
  <ellipse cx="32" cy="23" rx="8" ry="16" fill="none" stroke="#7d93b8" stroke-width="1.25"/>
  <path d="M16 23h32M19 14.5c8 3.5 18 3.5 26 0M19 31.5c8-3.5 18-3.5 26 0" fill="none" stroke="#7d93b8" stroke-width="1.25"/>
</svg>`;
const globeOut = render(globe, 64, 48);
fs.writeFileSync(path.join(outDir, "_globe.png"), globeOut.png);

console.log(`rendered ${count} flags + globe into ${outDir}`);
