import { moduleDirs } from "./modules.ts";
import { moduleId, runSpicetify } from "./spicetify.ts";

for (const dir of moduleDirs(process.argv.slice(2))) {
  runSpicetify(["pkg", "uninstall", moduleId(dir), "--cascade"]);
}
