import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { CallPillApp } from "./components/CallPillApp";
import "./styles/app.css";

const isCallPill =
  typeof window !== "undefined" &&
  new URLSearchParams(window.location.search).get("window") === "call-pill";

if (isCallPill && typeof document !== "undefined") {
  document.documentElement.classList.add("folio-call-pill-window");
}

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>{isCallPill ? <CallPillApp /> : <App />}</React.StrictMode>
);
