import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import OverlayApp from "./litesnap/OverlayApp";
import "./index.css";

const isOverlay = window.location.hash === "#/litesnap-overlay";

createRoot(document.getElementById("root")!).render(
  <StrictMode>{isOverlay ? <OverlayApp /> : <App />}</StrictMode>
);
