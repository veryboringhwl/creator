import { spawnSync } from "node:child_process";

const args = process.argv.slice(2);

for (const script of ["scripts/build.ts", "scripts/enable.ts", "scripts/watch.ts"]) {
  const result = spawnSync(process.execPath, ["run", script, ...args], { stdio: "inherit" });
  if ((result.status ?? 1) !== 0) process.exit(result.status ?? 1);
}
