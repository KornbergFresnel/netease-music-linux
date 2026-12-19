import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "../../index.css";
import { bootstrapTheme } from "../../lib/theme";
import { DesktopLyrics } from "./DesktopLyrics";

bootstrapTheme();

createRoot(document.getElementById("root") as HTMLElement).render(
  <StrictMode>
    <DesktopLyrics />
  </StrictMode>,
);
