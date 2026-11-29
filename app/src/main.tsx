import React from "react";
import ReactDOM from "react-dom/client";
import "@fontsource-variable/plus-jakarta-sans";
import "@fontsource-variable/geist-mono";
import "./styles.css";
import App from "./App";
import Pill from "./Pill";

// The pill window loads the same page with #pill.
const isPill = window.location.hash === "#pill";

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>{isPill ? <Pill /> : <App />}</React.StrictMode>,
);
