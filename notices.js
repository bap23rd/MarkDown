// Writes THIRD-PARTY-NOTICES.txt: the licences of everything built into the
// Windows program. Run after changing dependencies: node notices.js
const fs = require("fs");
const path = require("path");
const { execFileSync } = require("child_process");

const cargo = (...args) => execFileSync("cargo", args, { encoding: "utf8", maxBuffer: 1 << 26 });
const target = "x86_64-pc-windows-msvc";
const used = new Set(
  cargo("tree", "-p", "markdown", "--target", target, "-e", "normal", "--prefix", "none", "--format", "{p}")
    .split("\n")
    .map((line) => line.match(/^(\S+) v(\S+)/))
    .filter(Boolean)
    .map((m) => `${m[1]} ${m[2]}`),
);
const metadata = JSON.parse(cargo("metadata", "--format-version", "1", "--filter-platform", target));

const named = /^(licen[sc]e|copying|copyright|notice|unlicense)/i;
function files(folder, depth) {
  const found = [];
  for (const entry of fs.readdirSync(folder, { withFileTypes: true })) {
    const at = path.join(folder, entry.name);
    if (entry.isFile() && named.test(entry.name) && !/\.(rs|c|h)$/i.test(entry.name)) found.push(at);
    // Code in other languages carried inside a crate has its own.
    else if (entry.isDirectory() && depth > 0 && !["target", "tests", "benches", "examples"].includes(entry.name))
      found.push(...files(at, depth - 1));
  }
  return found;
}

const texts = new Map(); // text -> the crates it covers
const missing = [];
const crates = metadata.packages
  .filter((p) => p.source && used.has(`${p.name} ${p.version}`))
  .sort((a, b) => a.name.localeCompare(b.name) || a.version.localeCompare(b.version));
for (const p of crates) {
  let found = files(path.dirname(p.manifest_path), 3);
  // Where there is a choice, MIT is taken, and only its text is needed.
  if (/\bMIT\b/.test(p.license) && /\bOR\b|\//.test(p.license) && !/\bAND\b/.test(p.license)) {
    const mit = found.filter((f) => /mit|notice|copyright/i.test(path.basename(f)));
    if (mit.some((f) => /mit/i.test(path.basename(f)))) found = mit;
  }
  if (!found.length) missing.push(p);
  for (const file of found) {
    const text = fs.readFileSync(file, "utf8").replace(/\r\n/g, "\n").trim();
    if (!texts.has(text)) texts.set(text, new Set());
    texts.get(text).add(`${p.name} ${p.version}`);
  }
}

const rule = "=".repeat(78);
let out = `MarkDown includes the work of others. Their licences follow.

It is built with the Rust standard library (MIT or Apache-2.0), from
https://www.rust-lang.org.

${rule}
Libraries
${rule}

`;
for (const p of crates) out += `${p.name} ${p.version} (${p.license})${p.repository ? `\n    ${p.repository}` : ""}\n`;
for (const [text, names] of texts) out += `\n${rule}\n${[...names].join(", ")}\n${rule}\n\n${text}\n`;
if (missing.length) {
  out += `\n${rule}\nPublished without a licence file\n${rule}\n\n`;
  for (const p of missing) out += `${p.name} ${p.version}: ${p.license}. By ${p.authors.join(", ") || "its authors"}.\n`;
}
fs.writeFileSync("THIRD-PARTY-NOTICES.txt", out);
console.log(`${crates.length} libraries, ${texts.size} texts, ${Math.round(out.length / 1024)} KB`);
console.log("No licence file:", missing.map((p) => `${p.name} (${p.license})`).join(", ") || "none");
