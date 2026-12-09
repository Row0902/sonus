import "./styles.css";
import { mount } from "svelte";
import App from "./App.svelte";
import { beginStateStream } from "./state.svelte";

const target = document.getElementById("app");
if (target) {
  mount(App, { target });
  void beginStateStream();
}
