// Draws the MyKeySwitch application icon and packs a multi-size .ico.
// Usage: node app-icon.js <output.ico>
const fs = require("fs");
const path = require("path");
const { Resvg } = require("@resvg/resvg-js");

const outFile = process.argv[2] || path.join(__dirname, "..", "..", "assets", "app.ico");

const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="256" height="256" viewBox="0 0 256 256">
  <defs>
    <linearGradient id="bg" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="#2f7cf6"/>
      <stop offset="1" stop-color="#1248b8"/>
    </linearGradient>
  </defs>
  <rect x="8" y="8" width="240" height="240" rx="54" fill="url(#bg)"/>
  <rect x="34" y="62" width="188" height="126" rx="18" fill="#ffffff"/>
  <g fill="#b9cdf3">
    <rect x="48" y="76" width="22" height="20" rx="5"/>
    <rect x="78" y="76" width="22" height="20" rx="5"/>
    <rect x="108" y="76" width="22" height="20" rx="5"/>
    <rect x="138" y="76" width="22" height="20" rx="5"/>
    <rect x="168" y="76" width="22" height="20" rx="5"/>
    <rect x="48" y="104" width="22" height="20" rx="5"/>
    <rect x="78" y="104" width="22" height="20" rx="5"/>
    <rect x="108" y="104" width="22" height="20" rx="5"/>
    <rect x="138" y="104" width="22" height="20" rx="5"/>
    <rect x="168" y="104" width="22" height="20" rx="5"/>
    <rect x="48" y="132" width="30" height="20" rx="5"/>
    <rect x="86" y="132" width="96" height="20" rx="5"/>
    <rect x="190" y="132" width="14" height="20" rx="5"/>
  </g>
  <g>
    <rect x="154" y="154" width="64" height="48" rx="8" fill="#ffffff"/>
    <rect x="158" y="158" width="56" height="16" rx="3" fill="#d52b1e"/>
    <rect x="158" y="174" width="56" height="12" fill="#0039a6"/>
    <rect x="158" y="186" width="56" height="12" rx="3" fill="#d52b1e"/>
    <rect x="154" y="154" width="64" height="48" rx="8" fill="none" stroke="#1248b8" stroke-width="3"/>
  </g>
</svg>`;

const sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256];
const images = sizes.map((size) => {
  const resvg = new Resvg(svg, { fitTo: { mode: "width", value: size } });
  return { size, png: resvg.render().asPng() };
});

const header = Buffer.alloc(6);
header.writeUInt16LE(0, 0);
header.writeUInt16LE(1, 2); // icon
header.writeUInt16LE(images.length, 4);

const entries = [];
let offset = 6 + images.length * 16;
for (const { size, png } of images) {
  const entry = Buffer.alloc(16);
  entry.writeUInt8(size >= 256 ? 0 : size, 0);
  entry.writeUInt8(size >= 256 ? 0 : size, 1);
  entry.writeUInt8(0, 2);
  entry.writeUInt8(0, 3);
  entry.writeUInt16LE(1, 4); // planes
  entry.writeUInt16LE(32, 6); // bit count
  entry.writeUInt32LE(png.length, 8);
  entry.writeUInt32LE(offset, 12);
  entries.push(entry);
  offset += png.length;
}

fs.mkdirSync(path.dirname(outFile), { recursive: true });
fs.writeFileSync(outFile, Buffer.concat([header, ...entries, ...images.map((i) => i.png)]));
console.log(`wrote ${outFile} (${images.length} sizes)`);
