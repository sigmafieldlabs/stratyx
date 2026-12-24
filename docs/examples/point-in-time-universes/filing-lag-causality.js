import { Universe } from "stratyx";

const barsCsv = `symbol,open_ns,close_ns,open,high,low,close,volume
AAPL,1682812800000000000,1682899200000000000,168.00,170.00,167.50,169.50,500000
AAPL,1683417600000000000,1683504000000000000,169.50,172.50,169.00,172.00,520000
AAPL,1684022400000000000,1684108800000000000,172.00,173.50,171.50,173.00,540000
AAPL,1684627200000000000,1684713600000000000,173.00,176.00,172.50,175.20,560000
`;

const fundCsv = `symbol,period_end_ns,known_at_ns,metric,value
AAPL,1672444800000000000,1676419200000000000,eps,1.88
AAPL,1680220800000000000,1684108800000000000,eps,2.65
AAPL,1680220800000000000,1684108800000000000,fcf_yield,0.042
`;

const univ = Universe.fromBarsCsv(barsCsv, 100.0, fundCsv);
const preNs = 1683504000000000000;
const postNs = 1684108800000000000;

const preEps = univ.fundamentalAsOf("AAPL", "eps", preNs).toFixed(2);
const postEps = univ.fundamentalAsOf("AAPL", "eps", postNs).toFixed(2);
const preFcf = univ.fundamentalAsOf("AAPL", "fcf_yield", preNs) ?? "none";
const postFcf = univ.fundamentalAsOf("AAPL", "fcf_yield", postNs).toFixed(3);

console.log(`Before 10-Q filing: eps=${preEps} | fcf_yield=${preFcf}`);
console.log(`On 10-Q filing day: eps=${postEps} | fcf_yield=${postFcf}`);
