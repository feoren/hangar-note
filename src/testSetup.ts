// Runs before every test file (vite.config.ts, `setupFiles`): the tests render and translate in
// any language right away, as a window does once its dictionary has loaded.

import { LANGUAGES, loadDictionary } from "./i18n";

await Promise.all(LANGUAGES.map((language) => loadDictionary(language)));
