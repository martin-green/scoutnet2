/** Termin som text från termins-id: 20270 blir "VT 2027", 20261 "HT 2026". */
export const Term = (id: number) => `${id % 10 === 1 ? 'HT' : 'VT'} ${Math.floor(id / 10)}`;
