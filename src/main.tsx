import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import LongControlsApp from "./litesnap/LongControlsApp";
import OverlayApp from "./litesnap/OverlayApp";
import "./index.css";

const hash = window.location.hash;

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    {hash === "#/litesnap-overlay" ? (
      <OverlayApp />
    ) : hash === "#/litesnap-long-controls" ? (
      <LongControlsApp />
    ) : (
      <App />
    )}
  </StrictMode>
);
