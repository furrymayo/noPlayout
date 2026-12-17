// Web images: Usopp's Caleb-approved d064-wording.md, D64-01…80.
// Keep reasons and consequences separate: colour follows delivery, not the failure.
export const mediaW = {
  // D64-01
  SAVED: (type: string, size: string, w: number, h: number, time: string) => `Saved for offline · ${type} · ${size} · ${w} × ${h} · checked ${time}`,
  // D64-02, D64-03
  SAVING: 'Saving for offline…',
  CHECKING: 'Checking the website… The saved copy stays in use.',
  // D64-04, D64-05
  NOT_SAVED: 'Not saved for offline yet. On air it loads from the web.',
  PIN_LIMIT: 'Not saved for offline: this show already keeps 512 web images, the most it can. On air it loads from the web.',
  // D64-06 / D64-19, D64-07, D64-08
  USING_COPY: (time: string) => `Using the saved copy from ${time}.`,
  CHANGED: 'This image changed on the website since the show was saved.',
  LARGE: (w: number, h: number) => `Large image (${w} × ${h}). Images up to 2048 × 2048 use less memory on air.`,
  // D64-09 is reason + consequence; D64-10…18 below.
  REASONS: {
    unreachable: "The website can't be reached.",
    timeout: "The website didn't answer in time.",
    blockedAddress: "noPlayout doesn't load images from this address.",
    lanNotApproved: (host: string) => `Images from ${host} need your OK on this computer.`,
    notAnImage: 'This address gives a web page, not an image.',
    tooLarge: 'This image is too large.',
    unsafeSvg: "This SVG contains scripts or links to other files, so noPlayout won't use it.",
    tls: "The website's security certificate isn't valid, so noPlayout won't use it.",
    httpStatus: "The website won't send this image.",
  },
  // D64-10…18, “What to do” column.
  HELP: {
    unreachable: "Check this computer's internet connection, or try ↻ Refresh from web later.",
    timeout: 'Try ↻ Refresh from web later.',
    blockedAddress: "Addresses on this computer itself (such as localhost) and self-assigned addresses are never used for images, so a show file can't reach devices it shouldn't. Put the image on a website or a server on your network.",
    lanNotApproved: (host: string) => `${host} is a device on your local network. Press Allow… to let noPlayout load images from it.`,
    notAnImage: "Use the image's own address: right-click the image in a browser and choose Copy Image Address.",
    tooLarge: 'noPlayout takes images up to 16 MB (SVG up to 2 MB) and about 16 million pixels, such as 4096 × 4096.',
    unsafeSvg: 'Export it again as a plain SVG, or use a PNG.',
    tls: "noPlayout doesn't skip this check. Ask the website's owner, or use another address for the image.",
    httpStatus: 'Check the address: the image may have moved or been removed.',
  },
  // D64-20, D64-21, D64-22 (D64-23 lives in data.PATH_HINT).
  WEB: 'On air it loads from the web, if it can.',
  BLANKED: 'Not shown on air.',
  IMAGE_HINT: "A file in the graphic's package (assets/logo.png) or a web address (https://…). Web images are saved on this computer for offline use.",
  // D64-24…26
  TAG: 'image',
  TAG_BLANKED: (field: string, reason: string) => `${field} won't show on air: ${reason}`,
  TAG_NOT_SAVED: (field: string) => `${field} isn't saved for offline. On air it loads from the web.`,
  // D64-27…34
  ALLOW: 'Allow…',
  ALLOW_TITLE: (host: string) => `Allow images from ${host}?`,
  ALLOW_BODY: (host: string) => `${host} is a device on your local network, not a website. noPlayout loads images from devices on your network only after you allow them on this computer.`,
  ALLOW_SCOPE: 'This applies to every show on this computer, not only this one. Allow it if you know this device, such as a graphics or stats computer. Remove it any time in ⚙ Settings → General → Images from your network.',
  ALLOW_REDIRECT: (host: string) => `The website sends this image from ${host}, a device on your local network, not a website. noPlayout loads images from devices on your network only after you allow them on this computer.`,
  CANCEL: 'Cancel',
  ALLOW_BUTTON: (host: string) => `Allow ${host}`,
  ALLOWED: (host: string, field: string) => `Images from ${host} allowed on this computer. Saving ${field} for offline…`,
  ALLOW_FAILED: (host: string) => `Couldn't allow ${host}. Try again.`,
  // D64-35, D64-36
  REMOTE: (host: string) => `Images from ${host} can only be allowed on the playout computer. Open noPlayout there and press Allow… on the image.`,
  REMOTE_UNKNOWN: 'Images from devices on your local network can only be allowed on the playout computer. Open noPlayout there and press Allow… on the image.',
  // D64-37…41
  NETWORK_TITLE: 'Images from your network',
  NETWORK_HELP: "Devices on your local network that noPlayout may load web images from. Set on this computer only; shows don't carry it.",
  REMOVE: 'Remove',
  NETWORK_EMPTY: 'None. When a show uses an image from a device on your network, press Allow… on the image to add it here.',
  REMOVED: (host: string) => `Images from ${host} won't load in new web images. Copies already saved stay in use.`,
  // D64-42…44
  REFRESH: '↻ Refresh from web',
  CHECK_ALL: 'Check all web images',
  CHECKING_ALL: (n: number) => `Checking ${n} web ${n === 1 ? 'image' : 'images'}…`,
  NO_IMAGES: 'This show has no web images.',
  PREVIOUS: 'Use previous image',
  NEWER: 'Use newer image',
  // D64-46…49 (D64-45 has no button; D64-49 has no toast).
  UPDATED: (field: string) => `${field} updated from the web. Use previous image puts the old one back.`,
  NEXT_TAKE: 'The next TAKE shows it.',
  CHECKED_SAVED: (n: number) => `Checked ${n} web ${n === 1 ? 'image' : 'images'}: all saved for offline.`,
  CHECKED: (n: number, clauses: string) => `Checked ${n} web ${n === 1 ? 'image' : 'images'}: ${clauses}.`,
  CHECKED_CHANGED: (n: number) => `${n} changed`,
  CHECKED_KEPT: (n: number) => `${n} can't be loaded (saved copies kept)`,
  PREVIOUS_USED: (field: string, time: string) => `${field}: back to the image from ${time}. Use newer image swaps again.`,
  NEWER_USED: (field: string, time: string) => `${field}: using the newer image from ${time}.`,
  // D64-50…53
  AIR_COPY: (time: string) => `On air it keeps the image from ${time}. The next TAKE shows the new one.`,
  AIR_WEB: 'On air it loaded the image from the web. The next TAKE uses the saved copy.',
  AIR_NONE: 'On air it keeps the image it went on with. The next TAKE shows no image.',
  AIR_UNKNOWN: 'On air it keeps the image it went on with. The next TAKE shows the new one.',
  // D64-54…57, real plurals per §5 examples / W5.
  OPEN_SAVED: (n: number) => n === 1 ? 'The web image is saved for offline.' : `All ${n} web images saved for offline.`,
  OPEN_NOT_SAVED: (n: number, total: number) => `${n} of ${total} web ${total === 1 ? 'image' : 'images'} ${n === 1 ? "isn't" : "aren't"} saved for offline. Items marked ▲ image in the rundown load them from the web on air.`,
  OPEN_BLANKED: (n: number) => `${n} won't show on air: open the item marked ● ! image.`,
  OPEN_CHANGED: (n: number) => `${n} changed on the website since the show was saved; the new ${n === 1 ? 'image is' : 'images are'} in use.`,
  LATER: 'Later',
  // D64-58…62
  HEALTH_LABEL: 'Web images',
  HEALTH_SAVED: (n: number) => `${n} saved for offline`,
  HEALTH_NOT_SAVED: (a: number, n: number) => `${a} of ${n} not saved for offline`,
  HEALTH_BLANKED: (b: number) => `· ${b} won't show on air`,
  // D64-74…78 (+75r)
  CHECKED_NOT_SAVED: (n: number) => `${n} not saved for offline`,
  REFRESH_FAILED: (field: string) => `Couldn't refresh ${field}. Try again.`,
  SWITCH_FAILED: (field: string) => `Couldn't switch the image for ${field}. Try again.`,
  ACTION_REFUSED: (field: string, title: string) => `${field}: ${title}`,
  CHECK_ALL_FAILED: "Couldn't start checking web images. Try again.",
  NETWORK_REMOTE: 'Devices can be added or removed only on the playout computer.',
  NETWORK_REMOTE_EMPTY: 'None. Devices are added on the playout computer: press Allow… on the image there.',
  // D64-79, D64-80
  AIR_BLANK_COPY: 'On air it shows no image. The next TAKE shows the saved copy.',
  AIR_BLANK_WEB: 'On air it shows no image. The next TAKE loads the image from the web.',
} as const;
