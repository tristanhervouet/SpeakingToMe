import React from "react";
import ReactDOM from "react-dom/client";
import "@fontsource-variable/plus-jakarta-sans";
import "@fontsource-variable/geist-mono";
import "./styles.css";
import App from "./App";
import Bubble from "./Bubble";
import Menu from "./Menu";
import Pill from "./Pill";

// The pill, the floating button and the microphone menu load the same page
// with #pill / #bubble / #menu.
const view = window.location.hash;
const Root = view === "#pill" ? Pill : view === "#bubble" ? Bubble : view === "#menu" ? Menu : App;

// Made-up data for the README screenshots (dev server only, see demo.ts).
const demo = import.meta.env.DEV && location.search.includes("demo") ? import("./demo") : Promise.resolve();

demo.then(() =>
  ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
    <React.StrictMode>
      <Root />
    </React.StrictMode>,
  ),
);
