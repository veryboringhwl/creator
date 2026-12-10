import { spawnSync } from "node:child_process";

import { creatorBin } from "./creator.ts";
import { moduleDirs } from "./modules.ts";

const dirs = moduleDirs(process.argv.slice(2));
if (dirs.length === 0) {
  console.error("no modules with metadata.json found under modules/");
  process.exit(1);
}

const result = spawnSync(
  creatorBin(),
  ["watch", "--modules", ...dirs, "--source-map", "--react-compiler"],
  {
    stdio: "inherit"
  }
);
process.exit(result.status ?? 1);
