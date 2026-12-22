(() => {
  if (window.__franciumReaderLoaded) return;
  window.__franciumReaderLoaded = true;

  const notify = enabled => window.ipc?.postMessage(JSON.stringify({
    cmd: "reader-state",
    enabled
  }));
  const showMessage = text => {
    const message = document.createElement("div");
    message.textContent = text;
    message.style.cssText = "position:fixed;z-index:2147483647;right:20px;bottom:20px;" +
      "padding:10px 14px;border-radius:9px;background:#24262b;color:#fff;" +
      "font:13px 'Segoe UI',system-ui,sans-serif;box-shadow:0 6px 24px #0004";
    document.documentElement.append(message);
    setTimeout(() => message.remove(), 3500);
  };

  window.__franciumStartReader = () => {
    const candidates = [...document.querySelectorAll("article,main,[role='main']")];
    candidates.push(document.body);
    const source = candidates.filter(Boolean).map(element => ({
      element,
      text: (element.innerText || element.textContent || "").trim()
    })).sort((left, right) => right.text.length - left.text.length)[0];
    if (!source || source.text.length < 240) {
      showMessage("No readable article text was found.");
      notify(false);
      return;
    }

    const title = document.title || location.hostname;
    const paragraphs = source.text.split(/\n{2,}/).map(text => text.trim())
      .filter(text => text.length > 35).slice(0, 800);
    if (!paragraphs.length) {
      showMessage("No readable article text was found.");
      notify(false);
      return;
    }
    const page = document.createElement("main");
    page.style.cssText = "max-width:760px;margin:48px auto;padding:0 28px 80px;" +
      "font:18px/1.75 Georgia,'Times New Roman',serif;color:#20232a";
    const heading = document.createElement("h1");
    heading.textContent = title;
    heading.style.cssText = "font:600 36px/1.2 'Segoe UI',system-ui,sans-serif;margin:0 0 28px";
    page.append(heading);
    for (const text of paragraphs) {
      const paragraph = document.createElement("p");
      paragraph.textContent = text;
      page.append(paragraph);
    }
    const style = document.createElement("style");
    style.textContent = `html{color-scheme:light dark}body{margin:0;background:#fff;color:#20232a}
      @media(prefers-color-scheme:dark){body{background:#1f2024;color:#e8eaf0}
      main{color:#e8eaf0!important}h1{color:#fff!important}}
      button:focus-visible{outline:2px solid #ff5a36;outline-offset:3px}`;
    const exit = document.createElement("button");
    exit.textContent = "Exit reader";
    exit.style.cssText = "position:fixed;right:20px;bottom:20px;padding:9px 14px;" +
      "border:1px solid #8885;border-radius:999px;background:#ff5a36;color:#fff;" +
      "font:13px 'Segoe UI',system-ui,sans-serif;cursor:pointer";
    exit.onclick = () => window.ipc?.postMessage(JSON.stringify({ cmd: "reader-exit" }));
    document.body.replaceChildren(style, page, exit);
    document.body.style.cssText = "margin:0;min-height:100vh;background:#fff";
    notify(true);
  };
})();
