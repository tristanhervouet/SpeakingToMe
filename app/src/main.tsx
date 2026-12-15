import React from "react";
import ReactDOM from "react-dom/client";
import "@fontsource-variable/plus-jakarta-sans";
import "@fontsource-variable/geist-mono";
import "./styles.css";
import App from "./App";
import Bubble from "./Bubble";
import Flash from "./Flash";
import Menu from "./Menu";
import Pill from "./Pill";
import Proposal from "./Proposal";

// The pill, the floating button, the microphone menu, the correction
// bubble and the insertion effect load the same page with #pill / #bubble /
// #menu / #proposal / #flash.
const view = window.location.hash;
const views: Record<string, () => React.JSX.Element | null> = {
  "#pill": Pill,
  "#bubble": Bubble,
  "#menu": Menu,
  "#proposal": Proposal,
  "#flash": Flash,
};
const Root = views[view] ?? App;

// Made-up data for the README screenshots (dev server only, see demo.ts).
const demo = import.meta.env.DEV && location.search.includes("demo") ? import("./demo") : Promise.resolve();

demo.then(() =>
  ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
    <React.StrictMode>
      <Root />
    </React.StrictMode>,
  ),
);
