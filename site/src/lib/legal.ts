export const OPERATOR = {
  name: "Daniel Sticker",
  address: { streetAddress: "Jülicher Str. 209q/s", postalCode: "52070", addressLocality: "Aachen", addressCountry: "DE" },
  email: "daniel@sticker.name",
} as const;

export const shownEmail = OPERATOR.email.replace("@", " [at] ").replace(/\.(?=[^.]+$)/, " [dot] ");

export const postalLines = [
  OPERATOR.name,
  OPERATOR.address.streetAddress,
  `${OPERATOR.address.postalCode} ${OPERATOR.address.addressLocality}`,
  "Germany",
] as const;
