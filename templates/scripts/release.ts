import { spawnSync } from "node:child_process";

import { creatorBin } from "./creator.ts";
import { moduleDirs } from "./modules.ts";

const dirs = moduleDirs(process.argv.slice(2));
if (dirs.length === 0) {
  console.error("no modules with metadata.json found under modules/");
  process.exit(1);
}

const creatorArgs = [
  "release",
  ...dirs.flatMap((dir) => ["-i", dir]),
  "--output-dir",
  "dist",
  "--catalog",
  process.env["MODULES_CATALOG"] ?? "vault.json",
  "--react-compiler"
];

const downloadBase = process.env["MODULES_DOWNLOAD_BASE"];
if (downloadBase) creatorArgs.push("--download-base-url", downloadBase);

const result = spawnSync(creatorBin(), creatorArgs, { stdio: "inherit" });
process.exit(result.status ?? 1);
