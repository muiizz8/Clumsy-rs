import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import "./style.css";

const moduleSpecs = {
  lag: {
    title: "Lag",
    fields: [{ key: "delay_ms", label: "Delay (ms)", min: 0, max: 15000, step: 1 }],
  },
  drop: {
    title: "Drop",
    fields: [{ key: "chance_pct", label: "Chance (%)", min: 0, max: 100, step: 0.1 }],
  },
  throttle: {
    title: "Throttle",
    fields: [
      { key: "chance_pct", label: "Chance (%)", min: 0, max: 100, step: 0.1 },
      { key: "frame_ms", label: "Timeframe (ms)", min: 0, max: 1000, step: 1 },
      { key: "drop_throttled", label: "Drop Throttled", checkbox: true },
    ],
  },
  duplicate: {
    title: "Duplicate",
    fields: [
      { key: "chance_pct", label: "Chance (%)", min: 0, max: 100, step: 0.1 },
      { key: "copies", label: "Copies", min: 1, max: 50, step: 1 },
    ],
  },
  out_of_order: {
    title: "Out of order",
    fields: [{ key: "chance_pct", label: "Chance (%)", min: 0, max: 100, step: 0.1 }],
  },
  tamper: {
    title: "Tamper",
    fields: [{ key: "chance_pct", label: "Chance (%)", min: 0, max: 100, step: 0.1 }],
  },
  reset: {
    title: "Reset",
    fields: [{ key: "chance_pct", label: "Chance (%)", min: 0, max: 100, step: 0.1 }],
  },
  bandwidth: {
    title: "Bandwidth",
    fields: [{ key: "limit_kbps", label: "Limit (KB/s)", min: 0, max: 1000000, step: 1 }],
  },
};

let config = null;

const statusEl = document.getElementById("status");
const errorEl = document.getElementById("error");
const filterEl = document.getElementById("filter");
const startBtn = document.getElementById("start");
const stopBtn = document.getElementById("stop");
const modulesEl = document.getElementById("modules");
const presetSelect = document.getElementById("preset-select");
const presetName = document.getElementById("preset-name");
const presetSave = document.getElementById("preset-save");
const presetLoad = document.getElementById("preset-load");
const presetDelete = document.getElementById("preset-delete");

function showError(message) {
  errorEl.textContent = message ?? "";
  errorEl.hidden = !message;
}

function setRunning(running, error = null) {
  statusEl.textContent = running ? "Running" : "Stopped";
  statusEl.className = `badge ${running ? "running" : ""}`;
  startBtn.disabled = running;
  stopBtn.disabled = !running;
  filterEl.disabled = running;
  if (error !== null) showError(error);
}

function renderModules() {
  modulesEl.replaceChildren();
  for (const [name, spec] of Object.entries(moduleSpecs)) {
    const card = document.createElement("section");
    card.className = "card module";

    const header = document.createElement("label");
    header.className = "module-header";
    const enabled = document.createElement("input");
    enabled.type = "checkbox";
    header.append(enabled, document.createTextNode(` ${spec.title}`));
    card.append(header);

    const row = document.createElement("div");
    row.className = "row";
    const controls = {};

    for (const key of ["inbound", "outbound"]) {
      const label = document.createElement("label");
      const checkbox = document.createElement("input");
      checkbox.type = "checkbox";
      label.append(checkbox, document.createTextNode(` ${key === "inbound" ? "Inbound" : "Outbound"}`));
      row.append(label);
      controls[key] = checkbox;
    }

    for (const field of spec.fields) {
      const label = document.createElement("label");
      const input = document.createElement("input");
      if (field.checkbox) {
        input.type = "checkbox";
        label.append(input, document.createTextNode(` ${field.label}`));
      } else {
        input.type = "number";
        input.min = field.min;
        input.max = field.max;
        input.step = field.step;
        label.className = "field";
        label.append(document.createTextNode(field.label), input);
      }
      row.append(label);
      controls[field.key] = input;
    }
    card.append(row);
    modulesEl.append(card);

    const update = async () => {
      const settings = { module: name, enabled: enabled.checked };
      for (const [key, input] of Object.entries(controls)) {
        settings[key] = input.type === "checkbox" ? input.checked : Number(input.value);
      }
      try {
        config = await invoke("set_module", { settings });
        showError(null);
      } catch (err) {
        showError(String(err));
      }
    };

    enabled.addEventListener("change", update);
    for (const input of Object.values(controls)) {
      input.addEventListener("change", update);
    }

    const values = config[name] || {};
    enabled.checked = Boolean(values.enabled);
    for (const [key, input] of Object.entries(controls)) {
      if (input.type === "checkbox") input.checked = Boolean(values[key]);
      else input.value = values[key] ?? 0;
    }
  }
}

async function refreshPresets() {
  try {
    const names = await invoke("list_presets");
    presetSelect.replaceChildren(new Option("(presets)", ""));
    for (const name of names) presetSelect.add(new Option(name, name));
  } catch (err) {
    // non-fatal
  }
}

startBtn.addEventListener("click", async () => {
  showError(null);
  try {
    const status = await invoke("start", { filter: filterEl.value });
    setRunning(status.running, status.error);
  } catch (err) {
    setRunning(false, String(err));
  }
});

stopBtn.addEventListener("click", async () => {
  try {
    const status = await invoke("stop");
    setRunning(status.running, status.error);
  } catch (err) {
    showError(String(err));
  }
});

presetSave.addEventListener("click", async () => {
  const name = presetName.value.trim() || presetSelect.value;
  if (!name) return showError("Preset name is required.");
  try {
    await invoke("save_preset", { name });
    presetName.value = name;
    await refreshPresets();
    presetSelect.value = name;
    showError(null);
  } catch (err) {
    showError(String(err));
  }
});

presetLoad.addEventListener("click", async () => {
  const name = presetSelect.value || presetName.value.trim();
  if (!name) return showError("Select a preset to load.");
  try {
    const preset = await invoke("load_preset", { name });
    config = preset.modules;
    filterEl.value = preset.filter;
    presetName.value = preset.name;
    renderModules();
    showError(null);
  } catch (err) {
    showError(String(err));
  }
});

presetDelete.addEventListener("click", async () => {
  const name = presetSelect.value || presetName.value.trim();
  if (!name) return showError("Select a preset to delete.");
  try {
    await invoke("delete_preset", { name });
    if (presetName.value.trim() === name) presetName.value = "";
    await refreshPresets();
    showError(null);
  } catch (err) {
    showError(String(err));
  }
});

presetSelect.addEventListener("change", () => {
  if (presetSelect.value) presetName.value = presetSelect.value;
});

if ("__TAURI_INTERNALS__" in window) {
  await listen("engine-status", (event) => setRunning(event.payload.running, event.payload.error));
  await listen("engine-stats", (event) => {
    const stats = event.payload;
    for (const key of ["received", "sent", "dropped", "delayed", "send_errors"]) {
      document.getElementById(`stat-${key.replace("_", "-")}`).textContent = stats[key];
    }
  });
  await listen("config-loaded", (event) => {
    config = event.payload.modules;
    filterEl.value = event.payload.filter;
    renderModules();
  });

  config = await invoke("get_config");
  renderModules();
  await refreshPresets();
} else {
  showError("Open this UI inside the clumsy-rs desktop app (cargo tauri dev).");
  startBtn.disabled = true;
}
