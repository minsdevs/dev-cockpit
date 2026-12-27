import React from "react";
import ReactDOM from "react-dom/client";
import { getCurrentWindow } from "@tauri-apps/api/window";
import App from "./App";
import "./styles.css";
import { AgentsWidget } from "./components/AgentsWidget";
import { AutomationsWidget } from "./components/AutomationsWidget";
import { DesktopWidget } from "./components/DesktopWidget";
import { LimitsWidget } from "./components/LimitsWidget";
import { StudyWidget } from "./components/StudyWidget";
import { TodoWidget } from "./components/TodoWidget";

// The panel is a native-feeling widget: no browser context menu.
document.addEventListener("contextmenu", (e) => {
  const t = e.target as HTMLElement | null;
  if (!t || !(t.tagName === "INPUT" || t.tagName === "TEXTAREA")) {
    e.preventDefault();
  }
});

/** Every window loads this page; its label says what it shows. */
function Window() {
  switch (getCurrentWindow().label) {
    case "widget":
      return <DesktopWidget />;
    case "limits-widget":
      return <LimitsWidget />;
    case "study-widget":
      return <StudyWidget />;
    case "agents-widget":
      return <AgentsWidget />;
    case "todo-widget":
      return <TodoWidget />;
    case "automations-widget":
      return <AutomationsWidget />;
    default:
      return <App />;
  }
}

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <Window />
  </React.StrictMode>,
);
