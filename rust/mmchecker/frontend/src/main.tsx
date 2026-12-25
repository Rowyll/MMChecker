import { createRoot } from "react-dom/client";

// Inter Variable, subset latin + cyrillic (см. fonts.css) — vite встраивает woff2.
import "./fonts.css";

import App from "./App";
import { ThemeProvider } from "./lib/theme";
import "./index.css";

createRoot(document.getElementById("root")!).render(
  <ThemeProvider>
    <App />
  </ThemeProvider>,
);
