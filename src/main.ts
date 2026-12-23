import { createApp } from "vue";
import "./assets/css/main.css";
import App from "./App.vue";
import ZeroHourOverlay from "./components/ZeroHourOverlay.vue";

const params = new URLSearchParams(window.location.search);
const isZeroHourOverlay = params.get("overlay") === "zero-hour";

createApp(isZeroHourOverlay ? ZeroHourOverlay : App).mount("#app");
