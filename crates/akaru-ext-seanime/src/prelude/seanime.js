(function (host) {
  const define = (name, value) =>
    Object.defineProperty(globalThis, name, { value, writable: true, configurable: true, enumerable: false });

  const isBytes = (value) => value instanceof ArrayBuffer || ArrayBuffer.isView(value);
  const bytesOf = (value) => {
    if (value instanceof ArrayBuffer) return new Uint8Array(value);
    if (ArrayBuffer.isView(value)) return new Uint8Array(value.buffer, value.byteOffset, value.byteLength);
    return null;
  };
  const freshBytes = (value) => {
    const view = bytesOf(value);
    return view === null ? new Uint8Array(0) : new Uint8Array(view);
  };
  const concatBytes = (parts) => {
    const total = parts.reduce((sum, part) => sum + part.length, 0);
    const joined = new Uint8Array(total);
    let offset = 0;
    for (const part of parts) {
      joined.set(part, offset);
      offset += part.length;
    }
    return joined;
  };
  const utf8 = (text) => host.utf8Encode(String(text));
  const toPlain = (value) => {
    if (value === undefined) return null;
    return JSON.parse(JSON.stringify(value) ?? "null");
  };

  const recentBinaryTexts = new Map();
  const rememberBinaryText = (text, bodyId) => {
    if (text.indexOf("�") === -1) return;
    recentBinaryTexts.set(text, bodyId);
    if (recentBinaryTexts.size > 8) recentBinaryTexts.delete(recentBinaryTexts.keys().next().value);
  };

  const headerToken = /^[!#$%&'*+\-.^_`|~0-9A-Za-z]+$/;
  const canonicalHeaderKey = (name) => {
    if (!headerToken.test(name)) return name;
    return name.toLowerCase().replace(/(^|-)([a-z])/g, (_, dash, letter) => dash + letter.toUpperCase());
  };

  const parseSetCookie = (line, cookies) => {
    const pair = line.split(";", 1)[0].trim();
    const at = pair.indexOf("=");
    if (at <= 0) return;
    const name = pair.slice(0, at).trim();
    let value = pair.slice(at + 1).trim();
    if (value.length > 1 && value.startsWith('"') && value.endsWith('"')) value = value.slice(1, -1);
    cookies[name] = value;
  };

  const buildResponse = (raw, requestedUrl, method) => {
    const rawHeaders = {};
    for (const [name, value] of raw.headers) {
      const key = canonicalHeaderKey(name);
      (rawHeaders[key] = rawHeaders[key] || []).push(value);
    }
    const headers = {};
    for (const key of Object.keys(rawHeaders)) headers[key] = rawHeaders[key][0];
    const cookies = {};
    for (const line of rawHeaders["Set-Cookie"] || []) parseSetCookie(line, cookies);

    const text = raw.text;
    rememberBinaryText(text, raw.bodyId);
    const declaredLength = Number.parseInt(headers["Content-Length"] ?? "", 10);

    let body;
    let parsed;
    let parsedOnce = false;
    const response = {
      status: raw.status,
      statusText: (raw.status + " " + raw.statusText).trim(),
      method,
      rawHeaders,
      headers,
      cookies,
      ok: raw.status >= 200 && raw.status <= 299,
      url: raw.redirected ? raw.url : requestedUrl,
      redirected: raw.redirected,
      contentType: headers["Content-Type"] ?? "",
      contentLength: Number.isFinite(declaredLength) ? declaredLength : -1,
      text: () => text,
      json: () => {
        if (!parsedOnce) {
          parsedOnce = true;
          try {
            parsed = text.length === 0 ? null : JSON.parse(text);
          } catch (_) {
            parsed = null;
          }
        }
        return parsed;
      },
    };
    Object.defineProperty(response, "body", {
      enumerable: true,
      configurable: true,
      get() {
        if (body === undefined) body = host.responseBytes(raw.bodyId) ?? utf8(text);
        return body;
      },
    });
    return response;
  };

  const readHeaders = (source) => {
    const pairs = [];
    if (source === undefined || source === null || typeof source !== "object") return pairs;
    if (typeof Headers === "function" && source instanceof Headers) {
      source.forEach((value, name) => pairs.push([name, value]));
      return pairs;
    }
    if (Array.isArray(source)) {
      for (const pair of source) if (Array.isArray(pair) && pair.length >= 2) pairs.push([String(pair[0]), String(pair[1])]);
      return pairs;
    }
    for (const name of Object.keys(source)) {
      if (typeof source[name] === "string") pairs.push([name, source[name]]);
    }
    return pairs;
  };

  const encodeBody = (body) => {
    if (body === undefined || body === null) return { bytes: undefined, contentType: "" };
    if (body instanceof FormData) return { bytes: body.getBuffer(), contentType: body.getContentType() };
    if (typeof body === "string") return { bytes: body, contentType: "" };
    if (isBytes(body)) return { bytes: freshBytes(body), contentType: "" };
    if (typeof URLSearchParams === "function" && body instanceof URLSearchParams) {
      return { bytes: body.toString(), contentType: "application/x-www-form-urlencoded" };
    }
    if (typeof body === "object" && !Array.isArray(body)) {
      return { bytes: JSON.stringify(body), contentType: "application/json" };
    }
    return { bytes: String(body), contentType: "" };
  };

  const abortReason = (signal) =>
    signal.reason !== undefined && signal.reason !== null ? signal.reason : new Error("AbortError: The operation was aborted");

  define("fetch", function fetch(input, options) {
    if (arguments.length === 0) throw new TypeError("fetch requires at least 1 argument");
    const url = typeof URL === "function" && input instanceof URL ? input.href : input;
    if (typeof url !== "string") throw new TypeError("URL parameter must be a string");

    const settings = options !== undefined && options !== null ? Object(options) : {};
    const method = typeof settings.method === "string" ? settings.method.toUpperCase() : "GET";
    const redirect = typeof settings.redirect === "string" ? settings.redirect : "follow";
    if (redirect !== "follow" && redirect !== "manual" && redirect !== "error") {
      return Promise.reject(new Error("invalid redirect option: " + redirect));
    }

    const signal = settings.signal && typeof settings.signal === "object" ? settings.signal : null;
    if (signal !== null && signal.aborted) return Promise.reject(abortReason(signal));

    const { bytes, contentType } = encodeBody(settings.body);
    let headers = readHeaders(settings.headers);
    if (contentType !== "") {
      headers = headers.filter(([name]) => name.toLowerCase() !== "content-type");
      headers.push(["Content-Type", contentType]);
    }

    const request = host
      .fetch({ url, method, headers, body: bytes, redirect })
      .then((raw) => buildResponse(raw, url, method));
    if (signal === null || typeof signal.addEventListener !== "function") return request;

    return new Promise((resolve, reject) => {
      signal.addEventListener("abort", () => reject(abortReason(signal)));
      request.then(resolve, reject);
    });
  });

  const selectionLike = (value) =>
    value !== null && typeof value === "object" && typeof value.find === "function" && typeof value.attr === "function";

  define("LoadDoc", function LoadDoc(markup) {
    if (arguments.length === 0) throw "missing argument";
    const root = host.htmlParse(String(markup));
    return function (selector) {
      if (selectionLike(selector)) return selector;
      if (typeof selector !== "string") throw new TypeError("argument is not a string");
      return root.find(selector);
    };
  });

  define("Doc", function Doc(markup) {
    if (arguments.length !== 1) return undefined;
    return host.htmlParse(String(markup));
  });

  const asBytesArgument = (value) => {
    const view = bytesOf(value);
    if (view !== null) return view;
    if (value instanceof WordArray) return value.bytes();
    return null;
  };

  const encoderOf = (parse, stringify, name) => ({
    parse(value) {
      if (arguments.length < 1) throw new TypeError("CryptoJS.enc." + name + ".parse requires at least 1 argument");
      if (value === undefined || value === null) return "";
      return parse(String(value)) ?? new Uint8Array(0);
    },
    stringify(value) {
      if (arguments.length < 1) throw new TypeError("CryptoJS.enc." + name + ".stringify requires at least 1 argument");
      if (value === undefined || value === null) return "";
      const bytes = asBytesArgument(value);
      return bytes === null ? "" : stringify(bytes);
    },
  });

  const base64Strict = (text) => host.base64Decode(text.replace(/[\r\n]/g, ""), false);
  const encoders = {
    Utf8: encoderOf(utf8, (bytes) => host.utf8Decode(bytes), "Utf8"),
    Base64: encoderOf(base64Strict, (bytes) => host.base64Encode(bytes, false), "Base64"),
    Hex: encoderOf((text) => host.hexDecode(text), (bytes) => host.hexEncode(bytes), "Hex"),
    Latin1: encoderOf((text) => host.latin1Encode(text), (bytes) => host.latin1Decode(bytes), "Latin1"),
    Utf16: encoderOf((text) => host.utf16Encode(text, false), (bytes) => host.utf16Decode(bytes, false), "Utf16"),
    Utf16LE: encoderOf((text) => host.utf16Encode(text, true), (bytes) => host.utf16Decode(bytes, true), "Utf16LE"),
  };

  class WordArray {
    #bytes;
    constructor(bytes, iv) {
      this.#bytes = bytes;
      this.iv = iv;
    }
    bytes() {
      return this.#bytes;
    }
    toString(encoder) {
      if (encoder === undefined) return host.base64Encode(this.#bytes, false);
      if (encoder === null || typeof encoder !== "object") {
        throw new TypeError("encoder parameter must be a CryptoJS.enc object");
      }
      if (typeof encoder.stringify === "function") return String(encoder.stringify(new Uint8Array(this.#bytes)));
      if ("stringify" in encoder) throw new TypeError("encoder.stringify must be a function");
      return host.utf8Decode(this.#bytes);
    }
  }

  const aesKey = (key) => {
    if (typeof key === "string") return utf8(key);
    const bytes = asBytesArgument(key);
    if (bytes === null) throw new TypeError("key parameter must be a string or an ArrayBuffer");
    return new Uint8Array(bytes);
  };
  const adjustKeyLength = (key) =>
    key.length === 16 || key.length === 24 || key.length === 32 ? key : host.digest("sha256", key);
  const configuredIv = (config) => {
    if (config === undefined || config === null) return null;
    const iv = asBytesArgument(config.iv);
    if (iv === null) throw new TypeError("iv parameter must be an ArrayBuffer");
    if (iv.length !== 16) throw new TypeError("IV length must be equal to block size (16 bytes for AES)");
    return new Uint8Array(iv);
  };
  const evpBytesToKey = (password, salt) => {
    const derived = [];
    let total = 0;
    let previous = new Uint8Array(0);
    while (total < 48) {
      previous = host.digest("md5", concatBytes([previous, password, salt]));
      derived.push(previous);
      total += previous.length;
    }
    const joined = concatBytes(derived);
    return { key: joined.slice(0, 32), iv: joined.slice(32, 48) };
  };
  const decodeCiphertext = (text) => {
    const decoded = base64Strict(text);
    if (decoded === null) throw new Error("Failed to decode ciphertext: illegal base64 data");
    return decoded;
  };
  const startsWithSalted = (bytes) =>
    bytes.length >= 16 && String.fromCharCode(...bytes.slice(0, 8)) === "Salted__";

  const AES = {
    encrypt(message, key, config) {
      if (arguments.length < 2) throw new TypeError("AES.encrypt requires at least 2 arguments");
      const keyBytes = adjustKeyLength(aesKey(key));
      const fixedIv = arguments.length > 2 ? configuredIv(config) : null;
      const iv = fixedIv ?? host.randomBytes(16);
      const sealed = host.aesCbc("encrypt", keyBytes, iv, utf8(String(message))) ?? new Uint8Array(0);
      const output = fixedIv === null ? concatBytes([iv, sealed]) : sealed;
      return new WordArray(output, iv);
    },
    decrypt(ciphertext, key, config) {
      if (arguments.length < 2) throw new TypeError("AES.decrypt requires at least 2 arguments");
      const password = aesKey(key);
      let keyBytes = adjustKeyLength(password);
      const fixedIv = arguments.length > 2 ? configuredIv(config) : null;
      const decoded = decodeCiphertext(String(ciphertext));

      let iv;
      let sealed;
      if (fixedIv !== null) {
        iv = fixedIv;
        sealed = decoded;
      } else if (startsWithSalted(decoded)) {
        const derived = evpBytesToKey(password, decoded.slice(8, 16));
        keyBytes = derived.key;
        iv = derived.iv;
        sealed = decoded.slice(16);
      } else if (decoded.length >= 16) {
        iv = decoded.slice(0, 16);
        sealed = decoded.slice(16);
      } else {
        return new WordArray(new Uint8Array(0), new Uint8Array(0));
      }

      const plain = host.aesCbc("decrypt", keyBytes, iv, sealed) ?? new Uint8Array(0);
      return new WordArray(plain, iv);
    },
  };
  define("CryptoJS", { AES, enc: encoders });

  const storeWatchers = new Map();
  const notifyWatcher = (key, value) => {
    const watcher = storeWatchers.get(key);
    if (watcher === undefined) return;
    queueMicrotask(() => watcher(toPlain(value)));
  };
  const storeRead = (key) => {
    const value = host.storeGet(String(key));
    return value === undefined ? null : value;
  };
  const storeWrite = (key, value) => {
    const plain = toPlain(value);
    host.storeSet(String(key), plain);
    notifyWatcher(String(key), plain);
  };
  const storeAll = () => {
    const all = {};
    for (const key of host.storeKeys()) all[key] = storeRead(key);
    return all;
  };
  const textOfJson = (data) => (isBytes(data) ? host.utf8Decode(data) : String(data));
  define("$store", {
    get: storeRead,
    getUnsafe: storeRead,
    set: (key, value) => {
      storeWrite(key, value);
    },
    length: () => host.storeKeys().length,
    remove: (key) => {
      host.storeRemove(String(key));
    },
    removeAll: () => {
      host.storeClear();
    },
    getAll: storeAll,
    getAllUnsafe: storeAll,
    has: (key) => host.storeHas(String(key)),
    getOrSet: (key, create) => {
      if (!host.storeHas(String(key))) storeWrite(key, typeof create === "function" ? create() : undefined);
      return storeRead(key);
    },
    setIfLessThanLimit: (key, value, limit) => {
      if (!host.storeHas(String(key)) && host.storeKeys().length >= Number(limit)) return false;
      storeWrite(key, value);
      return true;
    },
    unmarshalJSON: (data) => {
      const parsed = JSON.parse(textOfJson(data));
      for (const key of Object.keys(parsed ?? {})) storeWrite(key, parsed[key]);
    },
    marshalJSON: () => JSON.stringify(storeAll()),
    reset: (data) => {
      host.storeClear();
      for (const key of Object.keys(data ?? {})) storeWrite(key, data[key]);
    },
    values: () => host.storeKeys().map(storeRead),
    valuesUnsafe: () => host.storeKeys().map(storeRead),
    watch: (key, callback) => {
      const name = String(key);
      storeWatchers.set(name, callback);
      return () => {
        if (storeWatchers.get(name) === callback) storeWatchers.delete(name);
      };
    },
  });

  define("$getUserPreference", (key) => host.preference(String(key)));
  define("$sleep", (milliseconds) => {
    host.sleep(Number(milliseconds));
  });
  define("$isOffline", () => false);
  define("$toError", (raw) => (raw instanceof Error ? raw : new Error(String(raw))));
  define("$toString", (raw) => {
    if (raw === undefined || raw === null) return "";
    if (typeof raw === "string") return raw;
    if (typeof raw === "number" || typeof raw === "boolean" || typeof raw === "bigint") return String(raw);
    if (isBytes(raw)) return host.utf8Decode(raw);
    if (raw instanceof Error) return raw.message;
    return JSON.stringify(raw) ?? "";
  });
  define("$toBytes", (raw) => {
    if (typeof raw === "string") return utf8(raw);
    if (isBytes(raw)) return freshBytes(raw);
    return utf8(JSON.stringify(raw === undefined ? null : raw) ?? "null");
  });

  const readText = (path) => host.op("assets.readText", path);
  define("$akaru", { assets: { readText, readJson: (path) => JSON.parse(readText(path)) } });

  define("$habari", { parse: (filename) => host.op("habari.parse", String(filename)) });

  const scannerUtils = {};
  for (const name of [
    "normalizeTitle",
    "extractPartNumber",
    "extractSeasonNumber",
    "extractYear",
    "compareTitles",
    "findBestMatch",
    "getSignificantTokens",
    "buildSearchQuery",
    "buildAdvancedQuery",
    "sanitizeQuery",
    "buildSeasonQuery",
    "buildPartQuery",
    "buildSmartSearchTitles",
  ]) {
    scannerUtils[name] = (...args) => host.op("scannerUtils." + name, ...args.map((arg) => (arg === undefined ? null : toPlain(arg))));
  }
  define("$scannerUtils", scannerUtils);

  define("$torrentUtils", {
    getMagnetLinkFromTorrentData(data) {
      if (arguments.length < 1) throw new TypeError("getMagnetLinkFromTorrentData requires at least 1 argument");
      if (typeof data !== "string") throw new TypeError("argument is not a string");
      const bodyId = recentBinaryTexts.get(data);
      const original = bodyId === undefined ? undefined : host.responseBytes(bodyId);
      const bytes = original ?? utf8(data);
      return host.op("torrent.magnet", host.base64Encode(bytes, false));
    },
  });

  const formBoundary = () => host.hexEncode(host.randomBytes(30));
  const escapeFieldName = (name) => name.replace(/\\/g, "\\\\").replace(/"/g, '\\"');
  class FormData {
    #entries = [];
    #boundary = formBoundary();
    append(name, value) {
      this.#entries.push([String(name).trim(), String(value)]);
    }
    set(name, value) {
      const field = String(name).trim();
      const text = String(value);
      const at = this.#entries.findIndex(([key]) => key === field);
      if (at === -1) {
        this.#entries.push([field, text]);
        return;
      }
      this.#entries = this.#entries.filter(([key], index) => key !== field || index === at);
      this.#entries[at][1] = text;
    }
    delete(name) {
      const field = String(name).trim();
      this.#entries = this.#entries.filter(([key]) => key !== field);
    }
    get(name) {
      const field = String(name).trim();
      const entry = this.#entries.find(([key]) => key === field);
      return entry === undefined ? undefined : entry[1];
    }
    getAll(name) {
      const field = String(name).trim();
      return this.#entries.filter(([key]) => key === field).map(([, value]) => value);
    }
    has(name) {
      const field = String(name).trim();
      return this.#entries.some(([key]) => key === field);
    }
    entries() {
      return this.#entries.map(([key, value]) => [key, value]);
    }
    keys() {
      return [...new Set(this.#entries.map(([key]) => key))];
    }
    values() {
      return this.#entries.map(([, value]) => value);
    }
    forEach(callback, thisArg) {
      for (const [key, value] of this.entries()) callback.call(thisArg, value, key, this);
    }
    [Symbol.iterator]() {
      return this.entries()[Symbol.iterator]();
    }
    getContentType() {
      return "multipart/form-data; boundary=" + this.#boundary;
    }
    getBuffer() {
      const parts = this.#entries.map(
        ([key, value]) =>
          "--" + this.#boundary + "\r\nContent-Disposition: form-data; name=\"" + escapeFieldName(key) + "\"\r\n\r\n" + value + "\r\n",
      );
      return utf8(parts.join("") + "--" + this.#boundary + "--\r\n");
    }
  }
  define("FormData", FormData);

  const bufferEncoding = (encoding) => {
    const name = String(encoding ?? "utf8").toLowerCase();
    switch (name) {
      case "utf8":
      case "utf-8":
        return "utf8";
      case "base64":
        return "base64";
      case "base64url":
        return "base64url";
      case "hex":
        return "hex";
      case "latin1":
      case "binary":
        return "latin1";
      case "ascii":
        return "ascii";
      case "ucs2":
      case "ucs-2":
      case "utf16le":
      case "utf-16le":
        return "utf16le";
      default:
        throw new TypeError("Unknown encoding: " + encoding);
    }
  };
  const encodeText = (text, encoding) => {
    switch (bufferEncoding(encoding)) {
      case "utf8":
        return utf8(text);
      case "base64":
      case "base64url":
        return host.base64Decode(text, true) ?? new Uint8Array(0);
      case "hex": {
        const even = text.length % 2 === 0 ? text : text.slice(0, -1);
        const valid = even.match(/^(?:[0-9a-fA-F]{2})*/)[0];
        return host.hexDecode(valid) ?? new Uint8Array(0);
      }
      case "latin1":
      case "ascii":
        return host.latin1Encode(text);
      case "utf16le":
        return host.utf16Encode(text, true);
    }
  };
  const decodeText = (bytes, encoding) => {
    switch (bufferEncoding(encoding)) {
      case "utf8":
        return host.utf8Decode(bytes);
      case "base64":
        return host.base64Encode(bytes, false);
      case "base64url":
        return host.base64Encode(bytes, true);
      case "hex":
        return host.hexEncode(bytes);
      case "latin1":
        return host.latin1Decode(bytes);
      case "ascii":
        return host.latin1Decode(bytes.map((byte) => byte & 0x7f));
      case "utf16le":
        return host.utf16Decode(bytes.length % 2 === 0 ? bytes : bytes.slice(0, -1), true);
    }
  };

  class Buffer extends Uint8Array {
    static from(value, encodingOrOffset, length) {
      if (typeof value === "string") return Buffer.#wrap(encodeText(value, encodingOrOffset));
      if (value instanceof ArrayBuffer) {
        const offset = encodingOrOffset === undefined ? 0 : Number(encodingOrOffset);
        const size = length === undefined ? value.byteLength - offset : Number(length);
        return new Buffer(value, offset, size);
      }
      if (ArrayBuffer.isView(value)) return Buffer.#wrap(freshBytes(value));
      if (value !== null && typeof value === "object") {
        if (value.type === "Buffer" && Array.isArray(value.data)) return Buffer.#wrap(Uint8Array.from(value.data));
        if (typeof value.length === "number" || Array.isArray(value)) return Buffer.#wrap(Uint8Array.from(value));
      }
      throw new TypeError("The first argument must be of type string, Buffer, ArrayBuffer, Array, or Array-like Object");
    }
    static #wrap(bytes) {
      const buffer = new Buffer(bytes.length);
      buffer.set(bytes);
      return buffer;
    }
    static alloc(size, fill, encoding) {
      const buffer = new Buffer(Number(size));
      if (fill !== undefined && fill !== 0) buffer.fill(fill, 0, buffer.length, encoding);
      return buffer;
    }
    static allocUnsafe(size) {
      return new Buffer(Number(size));
    }
    static allocUnsafeSlow(size) {
      return new Buffer(Number(size));
    }
    static isBuffer(value) {
      return value instanceof Buffer;
    }
    static isEncoding(encoding) {
      try {
        bufferEncoding(encoding);
        return typeof encoding === "string";
      } catch (_) {
        return false;
      }
    }
    static byteLength(value, encoding) {
      if (typeof value === "string") return encodeText(value, encoding).length;
      return bytesOf(value)?.byteLength ?? 0;
    }
    static concat(list, totalLength) {
      const joined = concatBytes(list.map((item) => bytesOf(item) ?? new Uint8Array(0)));
      const size = totalLength === undefined ? joined.length : Number(totalLength);
      const buffer = new Buffer(size);
      buffer.set(joined.subarray(0, size));
      return buffer;
    }
    static compare(left, right) {
      return left.compare(right);
    }
    toString(encoding, start, end) {
      const from = start === undefined ? 0 : Math.max(0, Number(start));
      const to = end === undefined ? this.length : Math.min(this.length, Number(end));
      return decodeText(new Uint8Array(this.subarray(from, to)), encoding);
    }
    toJSON() {
      return { type: "Buffer", data: Array.from(this) };
    }
    equals(other) {
      return this.compare(other) === 0;
    }
    compare(other) {
      const right = bytesOf(other) ?? new Uint8Array(0);
      const shared = Math.min(this.length, right.length);
      for (let index = 0; index < shared; index += 1) {
        if (this[index] !== right[index]) return this[index] < right[index] ? -1 : 1;
      }
      return this.length === right.length ? 0 : this.length < right.length ? -1 : 1;
    }
    slice(start, end) {
      return this.subarray(start, end);
    }
    fill(value, offset, end, encoding) {
      if (typeof value === "string") {
        const pattern = encodeText(value, encoding);
        const from = offset === undefined ? 0 : Number(offset);
        const to = end === undefined ? this.length : Number(end);
        if (pattern.length === 0) return super.fill(0, from, to);
        for (let index = from; index < to; index += 1) this[index] = pattern[(index - from) % pattern.length];
        return this;
      }
      return super.fill(value, offset, end);
    }
    write(text, offset, length, encoding) {
      let from = 0;
      let limit;
      let chosen = encoding;
      if (typeof offset === "string") chosen = offset;
      else {
        from = offset === undefined ? 0 : Number(offset);
        if (typeof length === "string") chosen = length;
        else limit = length;
      }
      const bytes = encodeText(String(text), chosen);
      const count = Math.min(bytes.length, this.length - from, limit === undefined ? Infinity : Number(limit));
      this.set(bytes.subarray(0, count), from);
      return count;
    }
    copy(target, targetStart, sourceStart, sourceEnd) {
      const begin = sourceStart === undefined ? 0 : Number(sourceStart);
      const finish = sourceEnd === undefined ? this.length : Number(sourceEnd);
      const at = targetStart === undefined ? 0 : Number(targetStart);
      const chunk = this.subarray(begin, Math.min(finish, begin + target.length - at));
      target.set(chunk, at);
      return chunk.length;
    }
    readUInt8(offset = 0) {
      return this[offset];
    }
    readUInt16BE(offset = 0) {
      return new DataView(this.buffer, this.byteOffset).getUint16(offset, false);
    }
    readUInt16LE(offset = 0) {
      return new DataView(this.buffer, this.byteOffset).getUint16(offset, true);
    }
    readUInt32BE(offset = 0) {
      return new DataView(this.buffer, this.byteOffset).getUint32(offset, false);
    }
    readUInt32LE(offset = 0) {
      return new DataView(this.buffer, this.byteOffset).getUint32(offset, true);
    }
    readInt32BE(offset = 0) {
      return new DataView(this.buffer, this.byteOffset).getInt32(offset, false);
    }
    readInt32LE(offset = 0) {
      return new DataView(this.buffer, this.byteOffset).getInt32(offset, true);
    }
  }
  Buffer.prototype.readUint8 = Buffer.prototype.readUInt8;
  Buffer.prototype.readUint16BE = Buffer.prototype.readUInt16BE;
  Buffer.prototype.readUint16LE = Buffer.prototype.readUInt16LE;
  Buffer.prototype.readUint32BE = Buffer.prototype.readUInt32BE;
  Buffer.prototype.readUint32LE = Buffer.prototype.readUInt32LE;
  define("Buffer", Buffer);

  const providerMethods = (instance) => {
    const names = new Set();
    let current = instance;
    while (current !== null && current !== Object.prototype) {
      for (const name of Object.getOwnPropertyNames(current)) {
        if (name !== "constructor" && typeof instance[name] === "function") names.add(name);
      }
      current = Object.getPrototypeOf(current);
    }
    return [...names].sort();
  };

  const providerClass = () => globalThis.__akaruProvider;

  define("__akaruCall", async function (method, ...args) {
    recentBinaryTexts.clear();
    const Provider = providerClass();
    if (typeof Provider !== "function") throw new Error("the extension defines no Provider class");
    const instance = new Provider();
    const target = instance[method];
    if (method === "listNovels" && target == null) return [];
    if (typeof target !== "function") throw new Error("Provider has no method " + method);
    return toPlain(await target.apply(instance, args));
  });

  define("__akaruProbe", function () {
    const Provider = providerClass();
    if (typeof Provider !== "function") return { providerDefined: false, methods: [], constructorError: null };
    try {
      return { providerDefined: true, methods: providerMethods(new Provider()), constructorError: null };
    } catch (error) {
      return { providerDefined: true, methods: [], constructorError: String(error && error.message ? error.message : error) };
    }
  });
})(__akaru);
