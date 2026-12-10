(function (host) {
  const define = (name, value) =>
    Object.defineProperty(globalThis, name, { value, writable: true, configurable: true, enumerable: false });

  const formatValue = (value, depth, seen) => {
    if (value === null) return "null";
    if (value === undefined) return "undefined";
    const kind = typeof value;
    if (kind === "string") return depth === 0 ? value : JSON.stringify(value);
    if (kind === "number" || kind === "boolean" || kind === "bigint") return String(value);
    if (kind === "symbol") return value.toString();
    if (kind === "function") return "[Function " + (value.name || "anonymous") + "]";
    if (value instanceof Error) return (value.name || "Error") + ": " + value.message;
    if (seen.has(value)) return "[Circular]";
    if (depth > 3) return Array.isArray(value) ? "[Array]" : "[Object]";
    seen.add(value);
    let text;
    if (Array.isArray(value)) {
      text = "[" + value.map((item) => formatValue(item, depth + 1, seen)).join(", ") + "]";
    } else {
      const entries = Object.keys(value).map((key) => key + ": " + formatValue(value[key], depth + 1, seen));
      text = "{ " + entries.join(", ") + " }";
    }
    seen.delete(value);
    return text;
  };
  const formatArgs = (args) => args.map((arg) => formatValue(arg, 0, new Set())).join(" ");
  const consoleObject = {};
  for (const level of ["log", "info", "warn", "error", "debug", "trace"]) {
    consoleObject[level] = (...args) => host.log(level, formatArgs(args));
  }
  consoleObject.dir = consoleObject.log;
  consoleObject.table = consoleObject.log;
  for (const ignored of ["time", "timeEnd", "timeLog", "group", "groupEnd", "groupCollapsed", "count", "countReset", "assert", "clear"]) {
    consoleObject[ignored] = () => {};
  }
  define("console", consoleObject);

  const formEncode = (text) =>
    encodeURIComponent(text)
      .replace(/[!'()~]/g, (c) => "%" + c.charCodeAt(0).toString(16).toUpperCase())
      .replace(/%20/g, "+");
  const formDecode = (text) => {
    const spaced = text.replace(/\+/g, " ");
    try {
      return decodeURIComponent(spaced);
    } catch (_) {
      return spaced;
    }
  };

  class URLSearchParams {
    constructor(init) {
      this._list = [];
      this._owner = null;
      if (init === undefined || init === null) return;
      if (init instanceof URLSearchParams) {
        this._list = init._list.map((pair) => [pair[0], pair[1]]);
      } else if (typeof init === "string") {
        this._parse(init);
      } else if (typeof init === "object" && typeof init[Symbol.iterator] === "function") {
        for (const pair of init) this._list.push([String(pair[0]), String(pair[1])]);
      } else if (typeof init === "object") {
        for (const key of Object.keys(init)) this._list.push([key, String(init[key])]);
      } else {
        this._parse(String(init));
      }
    }
    _parse(text) {
      this._list = [];
      const body = text.startsWith("?") ? text.slice(1) : text;
      if (body === "") return;
      for (const part of body.split("&")) {
        if (part === "") continue;
        const at = part.indexOf("=");
        const key = at === -1 ? part : part.slice(0, at);
        const value = at === -1 ? "" : part.slice(at + 1);
        this._list.push([formDecode(key), formDecode(value)]);
      }
    }
    _changed() {
      if (this._owner) this._owner._searchFromParams(this.toString());
    }
    get size() {
      return this._list.length;
    }
    append(name, value) {
      this._list.push([String(name), String(value)]);
      this._changed();
    }
    delete(name, value) {
      const key = String(name);
      this._list = this._list.filter((pair) => !(pair[0] === key && (value === undefined || pair[1] === String(value))));
      this._changed();
    }
    get(name) {
      const found = this._list.find((pair) => pair[0] === String(name));
      return found ? found[1] : null;
    }
    getAll(name) {
      return this._list.filter((pair) => pair[0] === String(name)).map((pair) => pair[1]);
    }
    has(name, value) {
      return this._list.some((pair) => pair[0] === String(name) && (value === undefined || pair[1] === String(value)));
    }
    set(name, value) {
      const key = String(name);
      const index = this._list.findIndex((pair) => pair[0] === key);
      if (index === -1) {
        this._list.push([key, String(value)]);
      } else {
        this._list[index][1] = String(value);
        this._list = this._list.filter((pair, position) => position <= index || pair[0] !== key);
      }
      this._changed();
    }
    sort() {
      this._list.sort((a, b) => (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0));
      this._changed();
    }
    forEach(callback, thisArg) {
      for (const pair of this._list) callback.call(thisArg, pair[1], pair[0], this);
    }
    keys() {
      return this._list.map((pair) => pair[0])[Symbol.iterator]();
    }
    values() {
      return this._list.map((pair) => pair[1])[Symbol.iterator]();
    }
    entries() {
      return this._list.map((pair) => [pair[0], pair[1]])[Symbol.iterator]();
    }
    [Symbol.iterator]() {
      return this.entries();
    }
    toString() {
      return this._list.map((pair) => formEncode(pair[0]) + "=" + formEncode(pair[1])).join("&");
    }
  }
  define("URLSearchParams", URLSearchParams);

  const urlComponents = ["href", "protocol", "username", "password", "host", "hostname", "port", "pathname", "search", "hash"];

  class URL {
    constructor(input, base) {
      this._parts = host.urlParse(String(input), base === undefined ? undefined : String(base));
      this._params = null;
    }
    static canParse(input, base) {
      try {
        new URL(input, base);
        return true;
      } catch (_) {
        return false;
      }
    }
    _apply(component, value) {
      this._parts = host.urlSet(this._parts.href, component, String(value));
      if (this._params && (component === "search" || component === "href")) {
        this._params._parse(this._parts.search);
      }
    }
    _searchFromParams(serialized) {
      this._parts = host.urlSet(this._parts.href, "search", serialized);
    }
    get origin() {
      return this._parts.origin;
    }
    get searchParams() {
      if (!this._params) {
        this._params = new URLSearchParams(this._parts.search);
        this._params._owner = this;
      }
      return this._params;
    }
    toString() {
      return this._parts.href;
    }
    toJSON() {
      return this._parts.href;
    }
  }
  for (const component of urlComponents) {
    Object.defineProperty(URL.prototype, component, {
      get() {
        return this._parts[component];
      },
      set(value) {
        this._apply(component, value);
      },
      configurable: true,
      enumerable: true,
    });
  }
  define("URL", URL);

  class TextEncoder {
    get encoding() {
      return "utf-8";
    }
    encode(text) {
      return host.utf8Encode(text === undefined ? "" : String(text));
    }
  }
  define("TextEncoder", TextEncoder);

  class TextDecoder {
    constructor(label) {
      const normalized = String(label === undefined ? "utf-8" : label).toLowerCase();
      this._encoding = normalized;
    }
    get encoding() {
      return this._encoding;
    }
    decode(bytes) {
      if (bytes === undefined) return "";
      switch (this._encoding) {
        case "utf-16le":
        case "utf-16":
          return host.utf16Decode(bytes, true);
        case "utf-16be":
          return host.utf16Decode(bytes, false);
        case "latin1":
        case "iso-8859-1":
        case "ascii":
        case "us-ascii":
        case "windows-1252":
          return host.latin1Decode(bytes);
        default:
          return host.utf8Decode(bytes);
      }
    }
  }
  define("TextDecoder", TextDecoder);

  define("atob", (text) => {
    const bytes = host.base64Decode(String(text), true);
    if (bytes === null) throw new Error("The string to be decoded is not correctly encoded.");
    return host.latin1Decode(bytes);
  });
  define("btoa", (text) => {
    const source = String(text);
    for (let index = 0; index < source.length; index++) {
      if (source.charCodeAt(index) > 255) throw new Error("The string to be encoded contains characters outside of the Latin1 range.");
    }
    return host.base64Encode(host.latin1Encode(source), false);
  });

  class Headers {
    constructor(init) {
      this._map = new Map();
      if (init === undefined || init === null) return;
      if (init instanceof Headers) {
        init.forEach((value, key) => this.append(key, value));
      } else if (typeof init[Symbol.iterator] === "function") {
        for (const pair of init) this.append(pair[0], pair[1]);
      } else {
        for (const key of Object.keys(init)) this.append(key, init[key]);
      }
    }
    append(name, value) {
      const key = String(name).toLowerCase();
      const existing = this._map.get(key);
      this._map.set(key, existing === undefined ? String(value) : existing + ", " + String(value));
    }
    set(name, value) {
      this._map.set(String(name).toLowerCase(), String(value));
    }
    get(name) {
      const value = this._map.get(String(name).toLowerCase());
      return value === undefined ? null : value;
    }
    has(name) {
      return this._map.has(String(name).toLowerCase());
    }
    delete(name) {
      this._map.delete(String(name).toLowerCase());
    }
    forEach(callback, thisArg) {
      for (const [key, value] of this._map) callback.call(thisArg, value, key, this);
    }
    keys() {
      return this._map.keys();
    }
    values() {
      return this._map.values();
    }
    entries() {
      return this._map.entries();
    }
    [Symbol.iterator]() {
      return this._map.entries();
    }
  }
  define("Headers", Headers);

  class AbortSignal {
    constructor() {
      this.aborted = false;
      this.reason = undefined;
      this.onabort = null;
      this._listeners = [];
    }
    addEventListener(type, listener) {
      if (type === "abort") this._listeners.push(listener);
    }
    removeEventListener(type, listener) {
      this._listeners = this._listeners.filter((item) => item !== listener);
    }
    throwIfAborted() {
      if (this.aborted) throw this.reason;
    }
    _abort(reason) {
      if (this.aborted) return;
      this.aborted = true;
      this.reason = reason === undefined ? new Error("AbortError: The operation was aborted") : reason;
      const event = { type: "abort", target: this };
      if (typeof this.onabort === "function") this.onabort(event);
      for (const listener of this._listeners) listener(event);
    }
    static abort(reason) {
      const signal = new AbortSignal();
      signal._abort(reason);
      return signal;
    }
    static timeout(milliseconds) {
      const signal = new AbortSignal();
      setTimeout(() => signal._abort(new Error("TimeoutError: The operation timed out")), milliseconds);
      return signal;
    }
  }
  class AbortController {
    constructor() {
      this.signal = new AbortSignal();
    }
    abort(reason) {
      this.signal._abort(reason);
    }
  }
  define("AbortSignal", AbortSignal);
  define("AbortController", AbortController);

  const timeOrigin = host.now();
  define("performance", {
    timeOrigin,
    now: () => host.now() - timeOrigin,
    mark: () => {},
    measure: () => {},
    getEntries: () => [],
    getEntriesByType: () => [],
    getEntriesByName: () => [],
  });
  define("queueMicrotask", (callback) => {
    Promise.resolve().then(callback);
  });
  define("structuredClone", (value) => (value === undefined ? undefined : JSON.parse(JSON.stringify(value))));

  const NativeDate = Date;
  const monthNames = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
  const namedZones = { z: 0, ut: 0, utc: 0, gmt: 0, est: -300, edt: -240, cst: -360, cdt: -300, mst: -420, mdt: -360, pst: -480, pdt: -420 };
  const timePattern = "(\\d{1,2}):(\\d{2})(?::(\\d{2})(?:[.,](\\d{1,9}))?)?\\s*([ap])?\\.?m?\\.?";
  const zonePattern = "(z|utc|gmt|ut|[ecmp][sd]t|(?:gmt|utc|ut)?\\s*[+-]\\d{1,2}(?::?\\d{2})?)?";
  const monthPattern = "(jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec)[a-z]*\\.?";
  const timeTail = "(?:(?:[\\s,t]+|\\s*,?\\s*at\\s+)" + timePattern + ")?\\s*" + zonePattern;
  const lenientDateForms = [
    { pattern: new RegExp("^(\\d{4})[-/.](\\d{1,2})[-/.](\\d{1,2})" + timeTail + "$", "i"), order: ["year", "month", "day"] },
    { pattern: new RegExp("^(\\d{1,2})[-/.](\\d{1,2})[-/.](\\d{2,4})" + timeTail + "$", "i"), order: ["first", "second", "year"] },
    { pattern: new RegExp("^(\\d{1,2})(?:st|nd|rd|th)?[\\s-]+" + monthPattern + ",?[\\s-]+(\\d{2,4})" + timeTail + "$", "i"), order: ["day", "monthName", "year"] },
    { pattern: new RegExp("^" + monthPattern + "[\\s-]+(\\d{1,2})(?:st|nd|rd|th)?,?[\\s-]+(\\d{2,4})" + timeTail + "$", "i"), order: ["monthName", "day", "year"] },
    { pattern: new RegExp("^" + monthPattern + "\\s+(\\d{1,2})\\s+" + timePattern + "\\s+(\\d{4})\\s*" + zonePattern + "$", "i"), order: ["monthName", "day"], timeFirst: true },
    { pattern: new RegExp("^" + monthPattern + ",?\\s+(\\d{4})$", "i"), order: ["monthName", "year"] },
  ];

  const fullYear = (text) => {
    const year = Number(text);
    if (text.length > 2) return year;
    return year < 50 ? 2000 + year : 1900 + year;
  };
  const zoneOffsetMinutes = (text) => {
    if (text === undefined) return undefined;
    const compact = text.replace(/\s+/g, "").toLowerCase();
    if (compact in namedZones) return namedZones[compact];
    const offset = /^(?:gmt|utc|ut)?([+-])(\d{1,2}):?(\d{2})?$/.exec(compact);
    if (!offset) return null;
    const hours = Number(offset[2]);
    const minutes = Number(offset[3] || 0);
    if (offset[2].length === 1 || hours > 23 || minutes > 59) return null;
    const total = hours * 60 + minutes;
    return offset[1] === "-" ? -total : total;
  };
  const clockHour = (hour, meridiem) => {
    if (!meridiem) return hour;
    if (hour < 1 || hour > 12) return NaN;
    const afternoon = meridiem.toLowerCase() === "p";
    if (hour === 12) return afternoon ? 12 : 0;
    return afternoon ? hour + 12 : hour;
  };
  const dateFields = (form, groups) => {
    const fields = {};
    let index = 0;
    for (const name of form.order) {
      fields[name] = groups[index];
      index += 1;
    }
    const time = groups.slice(index, index + 5);
    index += 5;
    if (form.timeFirst) {
      fields.year = groups[index];
      index += 1;
    }
    fields.time = time;
    fields.zone = groups[index];
    return fields;
  };
  const calendarDate = (fields) => {
    if (fields.monthName !== undefined) {
      return {
        year: fullYear(fields.year),
        month: monthNames.indexOf(fields.monthName.toLowerCase()),
        day: fields.day === undefined ? 1 : Number(fields.day),
      };
    }
    if (fields.first === undefined) {
      return { year: fullYear(fields.year), month: Number(fields.month) - 1, day: Number(fields.day) };
    }
    const first = Number(fields.first);
    const second = Number(fields.second);
    const dayFirst = first > 12 && second <= 12;
    return { year: fullYear(fields.year), month: (dayFirst ? second : first) - 1, day: dayFirst ? first : second };
  };
  const lenientDateValue = (input) => {
    const text = input
      .trim()
      .replace(/\s*\([^)]*\)$/, "")
      .replace(/^(?:mon|tue|wed|thu|fri|sat|sun)[a-z]*\.?,?\s*/i, "")
      .replace(/\s+/g, " ");
    for (const form of lenientDateForms) {
      const match = form.pattern.exec(text);
      if (!match) continue;
      const fields = dateFields(form, match.slice(1));
      const { year, month, day } = calendarDate(fields);
      const [hourText, minuteText, secondText, fractionText, meridiem] = fields.time;
      const hour = clockHour(Number(hourText || 0), meridiem);
      const minute = Number(minuteText || 0);
      const second = Number(secondText || 0);
      const millis = fractionText ? Number((fractionText + "00").slice(0, 3)) : 0;
      const zone = zoneOffsetMinutes(fields.zone);
      const inRange = month >= 0 && month < 12 && day >= 1 && day <= 31 && hour >= 0 && hour <= 24 && minute < 60 && second <= 60;
      if (!inRange || zone === null) return NaN;
      if (zone === undefined) return new NativeDate(year, month, day, hour, minute, second, millis).getTime();
      return NativeDate.UTC(year, month, day, hour, minute, second, millis) - zone * 60000;
    }
    return NaN;
  };
  const parseDate = (value) => {
    const native = NativeDate.parse(value);
    if (!Number.isNaN(native)) return native;
    return lenientDateValue(String(value));
  };
  function LenientDate(...args) {
    if (new.target === undefined) return NativeDate();
    const parsed = args.length === 1 && typeof args[0] === "string" ? [parseDate(args[0])] : args;
    return Reflect.construct(NativeDate, parsed, new.target);
  }
  Object.defineProperty(LenientDate, "name", { value: "Date" });
  Object.defineProperty(LenientDate, "length", { value: 7 });
  Object.defineProperty(LenientDate, "prototype", { value: NativeDate.prototype, writable: false });
  Object.defineProperty(NativeDate.prototype, "constructor", { value: LenientDate, writable: true, configurable: true, enumerable: false });
  for (const name of ["UTC", "now"]) {
    Object.defineProperty(LenientDate, name, { value: NativeDate[name], writable: true, configurable: true, enumerable: false });
  }
  Object.defineProperty(LenientDate, "parse", { value: parseDate, writable: true, configurable: true, enumerable: false });
  define("Date", LenientDate);
})(__satra);
