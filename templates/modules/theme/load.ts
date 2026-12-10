import { Color } from "/modules/std/api/index.ts";
import { createSchemer, PaletteTheme } from "/modules/style-smith/src/index.ts";

import type { LoadContext } from "/hooks/module.ts";

export default function (context: LoadContext) {
  const theme = new PaletteTheme({
    base: {
      backgroundBase: {
        dark: Color.fromHex("#121212"),
        light: Color.fromHex("#ffffff")
      },
      backgroundElevatedBase: {
        dark: Color.fromHex("#181818"),
        light: Color.fromHex("#f5f5f5")
      },
      textBase: {
        dark: Color.fromHex("#ffffff"),
        light: Color.fromHex("#121212")
      },
      textSubdued: {
        dark: Color.fromHex("#b3b3b3"),
        light: Color.fromHex("#535353")
      }
    },
    brightAccent: {
      textBrightAccent: {
        dark: Color.fromHex("#1ed760"),
        light: Color.fromHex("#1ed760")
      },
      essentialBrightAccent: {
        dark: Color.fromHex("#1ed760"),
        light: Color.fromHex("#1ed760")
      }
    }
  });

  createSchemer(context.module).registerPalette("theme", "{{MODULE_NAME}}", theme);

  const style = document.createElement("style");
  style.textContent = theme.getCSS();
  document.head.append(style);
  context.scope.defer(() => style.remove());
}
