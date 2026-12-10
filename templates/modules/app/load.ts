import { createRegistrar } from "/modules/std/core/index.ts";

import type { LoadContext } from "/hooks/module.ts";

export default async function (context: LoadContext) {
  const registrar = createRegistrar(context.scope);
}
