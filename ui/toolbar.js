(() => {
  const post = message => window.ipc.postMessage(JSON.stringify(message));
  const address = document.getElementById("address");
  const tabs = document.getElementById("tabs");
  let latestState = null;

  const applyTheme = () => {
    document.documentElement.dataset.theme =
      window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
  };
  applyTheme();
  window.matchMedia("(prefers-color-scheme: dark)").addEventListener("change", applyTheme);

  window.updateState = state => {
    latestState = state;
    tabs.replaceChildren();
    for (const tab of state.tabs) {
      const item = document.createElement("div");
      item.className = "tab" + (tab.id === state.active ? " active" : "");
      item.setAttribute("role", "tab");
      item.setAttribute("aria-selected", tab.id === state.active ? "true" : "false");

      if (tab.favicon) {
        const favicon = document.createElement("img");
        favicon.className = "favicon";
        favicon.src = tab.favicon;
        favicon.alt = "";
        favicon.onerror = () => {
          const fallback = document.createElement("span");
          fallback.className = "favicon-fallback";
          favicon.replaceWith(fallback);
        };
        item.append(favicon);
      } else {
        const fallback = document.createElement("span");
        fallback.className = "favicon-fallback";
        item.append(fallback);
      }

      const title = document.createElement("button");
      title.className = "tab-title";
      title.textContent = tab.title || "New tab";
      title.title = tab.title || "New tab";
      title.onclick = () => post({ cmd: "switch", id: tab.id });

      const close = document.createElement("button");
      close.className = "close";
      close.textContent = "×";
      close.title = "Close tab";
      close.onclick = event => {
        event.stopPropagation();
        post({ cmd: "close", id: tab.id });
      };
      item.append(title, close);
      tabs.append(item);
    }
    const add = document.createElement("button");
    add.id = "add";
    add.textContent = "+";
    add.title = "New tab";
    add.onclick = () => post({ cmd: "new" });
    tabs.append(add);
    if (document.activeElement !== address) address.value = state.url || "";
  };

  document.getElementById("back").onclick = () => post({ cmd: "back" });
  document.getElementById("forward").onclick = () => post({ cmd: "forward" });
  document.getElementById("reload").onclick = () => post({ cmd: "reload" });
  document.getElementById("home").onclick = () => post({ cmd: "home" });
  document.getElementById("devtools").onclick = () => post({ cmd: "devtools" });

  address.addEventListener("keydown", event => {
    if (event.key === "Enter") {
      post({ cmd: "navigate", value: address.value });
      address.blur();
    }
  });
  address.addEventListener("focus", () => { address.readOnly = false; });
  address.addEventListener("blur", () => {
    address.readOnly = true;
    if (latestState) address.value = latestState.url || "";
  });

  window.addEventListener("keydown", event => {
    const key = event.key.toLowerCase();
    if (event.ctrlKey && key === "t") { event.preventDefault(); post({ cmd: "new" }); }
    else if (event.ctrlKey && key === "w") { event.preventDefault(); post({ cmd: "close-active" }); }
    else if (event.ctrlKey && key === "l") { event.preventDefault(); address.focus(); address.select(); }
    else if (event.ctrlKey && event.key === "tab") { event.preventDefault(); post({ cmd: "next" }); }
    else if (event.ctrlKey && key === "r") { event.preventDefault(); post({ cmd: "reload" }); }
    else if (event.altKey && event.key === "arrowleft") { event.preventDefault(); post({ cmd: "back" }); }
    else if (event.altKey && event.key === "arrowright") { event.preventDefault(); post({ cmd: "forward" }); }
    else if (event.key === "F5") { event.preventDefault(); post({ cmd: "reload" }); }
    else if (event.key === "F12") { event.preventDefault(); post({ cmd: "devtools" }); }
  });
})();
