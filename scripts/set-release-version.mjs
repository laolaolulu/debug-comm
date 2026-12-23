import { readFileSync, writeFileSync } from "node:fs";

const tag = process.argv[2] ?? process.env.GITHUB_REF_NAME;
const match = /^v((?:0|[1-9]\d*)\.(?:0|[1-9]\d*)\.(?:0|[1-9]\d*))$/.exec(tag);
if (!match) throw new Error("Expected release tag vX.Y.Z, received " + tag);
const version = match[1];

const files = [
  "package.json",
  "src-tauri/tauri.conf.json",
  "src-tauri/Cargo.toml",
  "src-tauri/Cargo.lock",
];

const updates = files.map((file) => {
  const source = readFileSync(file, "utf8");
  const pattern = file.endsWith(".json")
    ? /^(\s*"version"\s*:\s*")[^"]+"/m
    : /^(name = "debug-comm"\r?\nversion = ")[^"]+"/m;
  if (!pattern.test(source)) throw new Error("Missing app version in " + file);
  const result = source.replace(pattern, (_, prefix) => prefix + version + '"');
  if (file.endsWith(".json") && JSON.parse(result).version !== version) {
    throw new Error("Unexpected version field in " + file);
  }
  return [file, result];
});

for (const [file, result] of updates) writeFileSync(file, result);
console.log("Release version " + version);
