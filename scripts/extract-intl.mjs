import { transformFileAsync } from "@babel/core";
import fs from "node:fs/promises";
import path from "node:path";
import reactIntlPlugin from "babel-plugin-react-intl";

const rootDir = process.cwd();
const srcDir = path.join(rootDir, "src");
const localesDir = path.join(srcDir, "locales");
const messageFilesDir = path.join(localesDir, "messages");
const zhCNPath = path.join(localesDir, "zh-CN.json");
const enUSPath = path.join(localesDir, "en-US.json");

const sourceExts = new Set([".ts", ".tsx", ".js", ".jsx"]);

async function listSourceFiles(dir) {
  const entries = await fs.readdir(dir, { withFileTypes: true });
  const files = [];

  for (const entry of entries) {
    const fullPath = path.join(dir, entry.name);

    if (entry.isDirectory()) {
      if (entry.name === "locales") {
        continue;
      }
      files.push(...(await listSourceFiles(fullPath)));
      continue;
    }

    if (entry.isFile() && sourceExts.has(path.extname(entry.name))) {
      files.push(fullPath);
    }
  }

  return files;
}

async function readJson(filePath) {
  try {
    return JSON.parse(await fs.readFile(filePath, "utf-8"));
  } catch {
    return {};
  }
}

function sortObject(value) {
  return Object.keys(value)
    .sort()
    .reduce((result, key) => {
      result[key] = value[key];
      return result;
    }, {});
}

function descriptorToMessageMap(descriptors) {
  return descriptors.reduce((result, descriptor) => {
    if (descriptor.id) {
      result[descriptor.id] = descriptor.defaultMessage ?? "";
    }
    return result;
  }, {});
}

async function extractFile(filePath) {
  const result = await transformFileAsync(filePath, {
    babelrc: false,
    configFile: false,
    code: false,
    ast: false,
    filename: filePath,
    parserOpts: {
      sourceType: "module",
      plugins: ["typescript", "jsx"],
    },
    plugins: [
      [
        reactIntlPlugin,
        {
          extractFromFormatMessageCall: true,
          extractSourceLocation: true,
        },
      ],
    ],
  });

  return result?.metadata?.["react-intl"]?.messages ?? [];
}

async function main() {
  await fs.mkdir(localesDir, { recursive: true });
  await fs.rm(messageFilesDir, { recursive: true, force: true });
  await fs.mkdir(messageFilesDir, { recursive: true });

  const files = await listSourceFiles(srcDir);
  const allDescriptors = [];

  for (const filePath of files) {
    const descriptors = await extractFile(filePath);
    if (descriptors.length === 0) {
      continue;
    }

    allDescriptors.push(...descriptors);

    const relativeName = path
      .relative(srcDir, filePath)
      .replace(/[\\/]/g, "__")
      .replace(/\.[^.]+$/, ".json");
    await fs.writeFile(
      path.join(messageFilesDir, relativeName),
      `${JSON.stringify(descriptors, null, 2)}\n`,
      "utf-8",
    );
  }

  const zhCNMessages = sortObject(descriptorToMessageMap(allDescriptors));
  const previousEnUS = await readJson(enUSPath);
  const enUSMessages = sortObject(
    Object.keys(zhCNMessages).reduce((result, key) => {
      result[key] = previousEnUS[key] || "";
      return result;
    }, {}),
  );

  await fs.writeFile(zhCNPath, `${JSON.stringify(zhCNMessages, null, 2)}\n`, "utf-8");
  await fs.writeFile(enUSPath, `${JSON.stringify(enUSMessages, null, 2)}\n`, "utf-8");

  console.log(`Extracted ${Object.keys(zhCNMessages).length} messages.`);
  console.log(`- ${path.relative(rootDir, zhCNPath)}`);
  console.log(`- ${path.relative(rootDir, enUSPath)}`);
  console.log(`- ${path.relative(rootDir, messageFilesDir)}`);
}

main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
