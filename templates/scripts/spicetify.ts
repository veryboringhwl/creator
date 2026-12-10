import { spawnSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";

export function moduleId(dir: string): string {
  const metadataPath = join(dir, "metadata.json");
  if (!existsSync(metadataPath)) {
    throw new Error(`${dir} has no metadata.json`);
  }

  const metadata = JSON.parse(readFileSync(metadataPath, "utf8")) as {
    name: string;
    version: string;
  };
  return `${metadata.name}@${metadata.version}`;
}

export function runSpicetify(args: string[]): void {
  const result = spawnSync("spicetify", args, { stdio: "inherit" });
  if (result.error || result.status !== 0) {
    throw result.error ?? new Error(`spicetify ${args.join(" ")} exited ${String(result.status)}`);
  }
}
