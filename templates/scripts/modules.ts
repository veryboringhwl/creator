import { existsSync, readdirSync } from "node:fs";
import { join, resolve } from "node:path";

export function moduleDirs(args: string[]): string[] {
  const roots = args.length > 0 ? args.map((arg) => resolve(arg)) : [resolve("modules")];
  const dirs: string[] = [];

  for (const root of roots) {
    if (existsSync(join(root, "metadata.json"))) {
      dirs.push(root);
      continue;
    }

    if (!existsSync(root)) continue;
    for (const entry of readdirSync(root, { withFileTypes: true })) {
      if (!entry.isDirectory()) continue;
      const candidate = join(root, entry.name);
      if (existsSync(join(candidate, "metadata.json"))) dirs.push(candidate);
    }
  }

  return dirs;
}
