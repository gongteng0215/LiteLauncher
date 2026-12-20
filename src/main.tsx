import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import LongControlsApp from "./litesnap/LongControlsApp";
import OverlayApp from "./litesnap/OverlayApp";
import PluginWidgetApp from "./plugins/PluginWidgetApp";
import ReminderAlertApp from "./plugins/ReminderAlertApp";
import "./index.css";

const hash = window.location.hash;

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    {hash === "#/litesnap-overlay" ? (
      <OverlayApp />
    ) : hash === "#/litesnap-long-controls" ? (
      <LongControlsApp />
    ) : hash === "#/reminder-alert" ? (
      <ReminderAlertApp />
    ) : hash.startsWith("#/plugin-widget") ? (
      <PluginWidgetApp />
    ) : (
      <App />
    )}
  </StrictMode>
);
