(() => {
  if (window.__franciumPrivacyLoaded) return;
  window.__franciumPrivacyLoaded = true;

  const tabId = __TAB_ID__;
  const adHosts = __AD_HOSTS__;
  const trackerHosts = __TRACKER_HOSTS__;
  let settings = __SETTINGS__;
  const fingerprintSeed = __FINGERPRINT_SEED__ >>> 0;
  // Origins where the user switched blocking off.
  let exceptions = __EXCEPTIONS__;
  // Frames follow the site in the address bar, not their own origin.
  const siteOrigin = () => {
    const ancestors = location.ancestorOrigins;
    return ancestors && ancestors.length ? ancestors[ancestors.length - 1] : location.origin;
  };
  const paused = () => exceptions.includes(siteOrigin());
  const hidden = new Map();
  const adSelector = ".ad,.ads,.advert,.advertisement,.sponsored,[id*='google_ads'],[data-ad-slot]";
  const bannerSelector = "#onetrust-banner-sdk,#onetrust-consent-sdk,#CybotCookiebotDialog,#qc-cmp2-container,#didomi-host,.osano-cm-window,[id*='cookie-banner' i],[class*='cookie-banner' i],[id*='consent-banner' i],[class*='consent-banner' i]";
  const blockedPixel = "data:image/gif;base64,R0lGODlhAQABAAD/ACwAAAAAAQABAAACADs=";

  const navigatorPrototype = Object.getPrototypeOf(navigator);
  for (const [property, value] of [
    ["hardwareConcurrency", fingerprintSeed & 1 ? 8 : 4],
    ["deviceMemory", 8]
  ]) {
    const descriptor = Object.getOwnPropertyDescriptor(navigatorPrototype, property);
    if (descriptor && descriptor.configurable === false) continue;
    const originalValue = navigator[property];
    Object.defineProperty(navigatorPrototype, property, {
      configurable: true,
      enumerable: descriptor ? descriptor.enumerable : true,
      get() {
        return settings.fingerprint_noise ? value : originalValue;
      }
    });
  }

  const canvasContext = window.CanvasRenderingContext2D && CanvasRenderingContext2D.prototype;
  if (canvasContext && canvasContext.getImageData && canvasContext.putImageData) {
    const nativeGetImageData = canvasContext.getImageData;
    const nativePutImageData = canvasContext.putImageData;
    const perturbPixels = (data, width, height) => {
      const pixels = Math.floor(data.length / 4);
      for (let index = 0; index < Math.min(3, pixels); index += 1) {
        const hash = (fingerprintSeed ^
          Math.imul(width, 0x45d9f3b) ^
          Math.imul(height, 0x27d4eb2d) ^
          Math.imul(index + 1, 0x9e3779b9)) >>> 0;
        const pixel = hash % pixels;
        data[pixel * 4 + ((hash >>> 16) % 3)] ^= 1;
      }
    };
    const withNoisyCanvas = (canvas, callback) => {
      if (!settings.fingerprint_noise || canvas.width * canvas.height > 1000000) {
        return callback();
      }
      const context = canvas.getContext("2d");
      if (!context || canvas.width === 0 || canvas.height === 0) return callback();
      const image = nativeGetImageData.call(context, 0, 0, canvas.width, canvas.height);
      const original = new Uint8ClampedArray(image.data);
      perturbPixels(image.data, canvas.width, canvas.height);
      nativePutImageData.call(context, image, 0, 0);
      try {
        return callback();
      } finally {
        image.data.set(original);
        nativePutImageData.call(context, image, 0, 0);
      }
    };

    canvasContext.getImageData = function() {
      const image = nativeGetImageData.apply(this, arguments);
      if (settings.fingerprint_noise) {
        perturbPixels(image.data, image.width, image.height);
      }
      return image;
    };
    if (HTMLCanvasElement.prototype.toDataURL) {
      const nativeToDataURL = HTMLCanvasElement.prototype.toDataURL;
      HTMLCanvasElement.prototype.toDataURL = function() {
        const args = arguments;
        return withNoisyCanvas(this, () => nativeToDataURL.apply(this, args));
      };
    }
    if (HTMLCanvasElement.prototype.toBlob) {
      const nativeToBlob = HTMLCanvasElement.prototype.toBlob;
      HTMLCanvasElement.prototype.toBlob = function() {
        const args = arguments;
        return withNoisyCanvas(this, () => nativeToBlob.apply(this, args));
      };
    }
  }

  const oscillatorPrototype = window.OscillatorNode && OscillatorNode.prototype;
  if (oscillatorPrototype && oscillatorPrototype.start) {
    const nativeStart = oscillatorPrototype.start;
    const frequencyOffset = ((fingerprintSeed % 5) + 1) * 0.00001;
    oscillatorPrototype.start = function() {
      if (settings.fingerprint_noise && this.frequency) {
        this.frequency.value += frequencyOffset;
      }
      return nativeStart.apply(this, arguments);
    };
  }
  const analyserPrototype = window.AnalyserNode && AnalyserNode.prototype;
  if (analyserPrototype) {
    for (const method of ["getFloatFrequencyData", "getFloatTimeDomainData"]) {
      const nativeMethod = analyserPrototype[method];
      if (!nativeMethod) continue;
      analyserPrototype[method] = function(array) {
        const result = nativeMethod.apply(this, arguments);
        if (settings.fingerprint_noise && array instanceof Float32Array) {
          for (let index = 0; index < array.length; index += 1) {
            const hash = (fingerprintSeed ^ Math.imul(index + 1, 0x9e3779b9)) >>> 0;
            array[index] += ((hash & 0xff) / 255 - 0.5) * 0.0000002;
          }
        }
        return result;
      };
    }
  }

  const post = (kind, domain) => {
    if (window.ipc) {
      window.ipc.postMessage(JSON.stringify({ cmd: "privacy", id: tabId, kind, domain }));
    }
  };
  const hostname = value => {
    try {
      return new URL(String(value), location.href).hostname.toLowerCase();
    } catch (_) {
      return "";
    }
  };
  const matchesDomain = (host, domains) =>
    domains.some(domain => host === domain || host.endsWith("." + domain));
  const requestKind = value => {
    if (!settings.block_ads_trackers || paused()) return "";
    const host = hostname(value);
    if (matchesDomain(host, adHosts)) return "ad";
    if (matchesDomain(host, trackerHosts)) return "tracker";
    return "";
  };
  const reportBlocked = (kind, value) => {
    const host = hostname(value);
    if (kind && host) post(kind, host);
  };

  const originalFetch = window.fetch;
  if (originalFetch) {
    window.fetch = function(input) {
      const target = typeof input === "string" || input instanceof URL ? input : input && input.url;
      const kind = requestKind(target);
      if (kind) {
        reportBlocked(kind, target);
        return Promise.reject(new TypeError("Blocked by Francium Shield"));
      }
      return originalFetch.apply(this, arguments);
    };
  }

  if (window.XMLHttpRequest) {
    const originalOpen = XMLHttpRequest.prototype.open;
    const originalSend = XMLHttpRequest.prototype.send;
    XMLHttpRequest.prototype.open = function(method, url) {
      this.__franciumRequestUrl = url;
      return originalOpen.apply(this, arguments);
    };
    XMLHttpRequest.prototype.send = function() {
      const kind = requestKind(this.__franciumRequestUrl);
      if (kind) {
        reportBlocked(kind, this.__franciumRequestUrl);
        queueMicrotask(() => {
          this.dispatchEvent(new Event("error"));
          this.dispatchEvent(new Event("loadend"));
        });
        return;
      }
      return originalSend.apply(this, arguments);
    };
  }

  if (window.WebSocket) {
    const OriginalWebSocket = window.WebSocket;
    const ShieldWebSocket = function(url, protocols) {
      const kind = requestKind(url);
      if (kind) {
        reportBlocked(kind, url);
        throw new DOMException("Blocked by Francium Shield", "SecurityError");
      }
      return protocols === undefined
        ? new OriginalWebSocket(url)
        : new OriginalWebSocket(url, protocols);
    };
    Object.setPrototypeOf(ShieldWebSocket, OriginalWebSocket);
    ShieldWebSocket.prototype = OriginalWebSocket.prototype;
    window.WebSocket = ShieldWebSocket;
  }

  if (navigator.sendBeacon) {
    const originalSendBeacon = navigator.sendBeacon.bind(navigator);
    navigator.sendBeacon = (url, data) => {
      const kind = requestKind(url);
      if (kind) {
        reportBlocked(kind, url);
        return false;
      }
      return originalSendBeacon(url, data);
    };
  }

  const originalSetAttribute = Element.prototype.setAttribute;
  Element.prototype.setAttribute = function(name, value) {
    if (String(name).toLowerCase() === "src" && ["SCRIPT", "IMG", "IFRAME"].includes(this.tagName)) {
      const kind = requestKind(value);
      if (kind) {
        reportBlocked(kind, value);
        value = this.tagName === "IMG" ? blockedPixel : "about:blank";
      }
    }
    return originalSetAttribute.call(this, name, value);
  };

  for (const [Constructor, replacement] of [
    [window.HTMLScriptElement, "about:blank"],
    [window.HTMLImageElement, blockedPixel],
    [window.HTMLIFrameElement, "about:blank"]
  ]) {
    if (!Constructor) continue;
    const descriptor = Object.getOwnPropertyDescriptor(Constructor.prototype, "src");
    if (!descriptor || !descriptor.set || !descriptor.get) continue;
    Object.defineProperty(Constructor.prototype, "src", {
      configurable: descriptor.configurable,
      enumerable: descriptor.enumerable,
      get: descriptor.get,
      set(value) {
        const kind = requestKind(value);
        if (kind) {
          reportBlocked(kind, value);
          return descriptor.set.call(this, replacement);
        }
        return descriptor.set.call(this, value);
      }
    });
  }

  const hideMatching = (selector, kind, enabled) => {
    if (!enabled) return;
    document.querySelectorAll(selector).forEach(element => {
      if (hidden.has(element)) return;
      hidden.set(element, {
        kind,
        display: element.style.getPropertyValue("display"),
        priority: element.style.getPropertyPriority("display")
      });
      element.style.setProperty("display", "none", "important");
      post(kind === "ad" ? "ad_element" : kind, location.hostname);
    });
  };
  const restoreHidden = kind => {
    for (const [element, previous] of hidden) {
      if (kind && previous.kind !== kind) continue;
      if (previous.display) {
        element.style.setProperty("display", previous.display, previous.priority);
      } else {
        element.style.removeProperty("display");
      }
      hidden.delete(element);
    }
  };
  const scanElements = () => {
    const off = paused();
    if (settings.block_ads_trackers && !off) hideMatching(adSelector, "ad", true);
    else restoreHidden("ad");
    if (settings.hide_cookie_banners && !off) hideMatching(bannerSelector, "banner", true);
    else restoreHidden("banner");
  };
  let scanPending = false;
  const scheduleScan = () => {
    if (scanPending) return;
    scanPending = true;
    requestAnimationFrame(() => {
      scanPending = false;
      scanElements();
    });
  };
  const observer = new MutationObserver(scheduleScan);
  observer.observe(document, { childList: true, subtree: true });
  scanElements();

  window.__franciumSetExceptions = next => {
    exceptions = next;
    scanElements();
  };
  window.__franciumSetPrivacySettings = next => {
    settings = Object.assign({}, settings, next);
    scanElements();
  };
})();
