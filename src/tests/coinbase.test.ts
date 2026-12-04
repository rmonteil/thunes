import { describe, expect, it } from "vitest";
import { parseCoinbaseCsv } from "../lib/coinbase";

const CSV = `"You can use this transaction report to inform your likely tax obligations."
Transactions
User,Robin,id

ID,Timestamp,Transaction Type,Asset,Quantity Transacted,Price Currency,Price at Transaction,Subtotal,Total (inclusive of fees and/or spread),Fees and/or Spread,Notes
a1,2023-01-05 10:00:00 UTC,Buy,BTC,0.01,EUR,€15000.00,€150.00,€152.00,€2.00,"Bought 0.01 BTC for €152.00 EUR"
a2,2023-06-01 10:00:00 UTC,Advanced Trade Buy,ETH,1,EUR,"€1,700.00","€1,700.00","€1,710.50",€10.50,
a3,2024-02-01 10:00:00 UTC,Sell,BTC,0.005,EUR,€40000.00,€200.00,€-198.00,€2.00,
a4,2024-03-01 10:00:00 UTC,Receive,SOL,2,EUR,€100,,,,"from wallet"
a5,2024-04-01 10:00:00 UTC,Buy,ADA,10,USD,$0.5,$5,$5.10,$0.10,
`;

describe("export Coinbase", () => {
  it("additionne les achats et retire les ventes en euros", () => {
    const s = parseCoinbaseCsv(CSV);
    expect(s.investedCents).toBe(15200 + 171050 - 19800);
    expect(s.buys).toBe(2);
    expect(s.sells).toBe(1);
    expect(s.skipped).toBe(1);
    expect(s.first).toBe("2023-01-05");
    expect(s.last).toBe("2024-02-01");
  });
  it("refuse un fichier qui n'est pas un export Coinbase", () => {
    expect(() => parseCoinbaseCsv("a,b\n1,2")).toThrow(/Coinbase/);
  });
});
