import { moduleDirs } from "./modules.ts";
import { moduleId, runSpicetify } from "./spicetify.ts";

for (const dir of moduleDirs(process.argv.slice(2))) {
  const id = moduleId(dir);
  runSpicetify(["pkg", "install", id, dir]);
  runSpicetify(["pkg", "enable", id]);
}
