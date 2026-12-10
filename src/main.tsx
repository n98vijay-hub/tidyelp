import React from "react";
import ReactDOM from "react-dom/client";

// The same page serves the main window and the opt-in desktop Pip window.
const isPipWindow = new URLSearchParams(window.location.search).get("window") === "pip";

const load = isPipWindow ? import("./pipWindow") : import("./App");
load.then(({ default: Root }) =>
  ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
    <React.StrictMode>
      <Root />
    </React.StrictMode>,
  ),
);
