import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import "./styles.css";
import "./org/org.css";

const root = createRoot(document.getElementById("root")!);
if (location.hash === "#harness") {
  import("./loupe/harness").then(({ Harness }) => root.render(<StrictMode><Harness /></StrictMode>));
} else {
  root.render(
    <StrictMode>
      <App />
    </StrictMode>,
  );
}
