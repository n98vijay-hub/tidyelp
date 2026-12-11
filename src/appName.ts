// Turns raw process names into names people recognise.

const KNOWN: Record<string, string> = {
  "com.apple.virtualization.virtualmachine": "a virtual machine (often Docker or a Linux VM)",
  "com.apple.webkit.webcontent": "web pages in Safari or another app",
  "com.apple.webkit.gpu": "graphics for web pages",
  windowserver: "the Mac's display system",
  kernel_task: "the Mac's system core",
  "vmmem": "a virtual machine (often WSL or Docker)",
  "vmmemwsl": "the Windows Subsystem for Linux",
  "msmpeng.exe": "Microsoft Defender",
  "dwm.exe": "the Windows display system",
};

/** A friendlier name for a process, such as "Chrome" for "chrome.exe". */
export function friendlyAppName(raw: string): string {
  const name = raw.trim();
  const known = KNOWN[name.toLowerCase()];
  if (known) return known;
  // Reverse-DNS ids like "com.example.SomeHelper": use the last part, split into words.
  if (/^(com|org|io|net|app|dev)\.[\w-]+\.[\w.-]+$/i.test(name)) {
    const last = name.split(".").pop() ?? name;
    return last.replace(/([a-z])([A-Z])/g, "$1 $2");
  }
  return name.replace(/\.exe$/i, "");
}
