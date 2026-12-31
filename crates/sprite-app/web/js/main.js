import start from "../pkg/sqribu.js";
import { find } from "./page/dom.js";

const load = async () => {
  try {
    await start();
  } catch (error) {
    console.error(error);
    const text = find("#note p");
    text.textContent = text.dataset.failed;
  }
};

load();
