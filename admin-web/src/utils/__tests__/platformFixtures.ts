// 测试用 RSA 密钥与 X.509 证书夹具（本地生成的合成测试材料，非真实凭据）。

export const RSA_PRIVATE_KEY_2048 = `-----BEGIN PRIVATE KEY-----
MIIEvAIBADANBgkqhkiG9w0BAQEFAASCBKYwggSiAgEAAoIBAQC1S8BVOnV08Gol
iIyfA3uf5GFRfnfwfQn1DS/UD9yQh+9SfbPApKIR63uS6PiEM8g6ulzaXtYXVsZf
dlvjvOfAKZdyrPEWYiGUqQ7LpF6WZBV/Os+/PB0R/I+0Tp1IyMYfDoIQ0JUqhO6G
CNDR5y2elmpISWgzNL//gp7vaqD2TnNv+Mt+TYmsfw2ruL5EgyU2WMAOGgsKMg1j
GfNq873pP9FgcOA5j+MI8rzBoJmMfbY+B2QAOXHhD+MbsPRRkauhzc5Y/eEajIWd
yXQ7B3ePDRzE7s2UDprI7x+LwMFA+xl2Fy38CrwgntJ3Ba7OB7eS/Saj3OK3t1nA
Gh1UwFLxAgMBAAECggEAANkV5oLSMpM0IzuOUSlBzRDzMb+Y5ZrcyW+FECBTCJPd
hyoKcD3c5QmlekhlGYTepy6rY+6XtgQnA/fgjLzGa+V4ksCIv/vtcAhykXox9+Zd
MYsyVlDHH910bx7t2P2ua+NZm/pGc6yA60cpMeLQzu92wmKMg8PNBkUOQ6yrdtIh
ArxLspmIKaRU86Cd6usGnDU7S769S0l4M1krK9ZxkvdDWwUg/NQP0Z7bn5oGst+W
FnVzXMc4LQBgX8VdhLFDdrr2C/Gg8IR4Sbty5MterhzMZL8vnjnBNW3rqIO3TxTU
92l93PXL/rSvn+D2FjX8LQQtUBMAVp1T+OoB+OE8wQKBgQDs/GFJGZyZQZpkGo2j
thVgptWOdWfrtvsiGDSsYbP4lJXIvVPs4PnTD2yYxH+9i6uKmT8cGY4Rsuaw88Ep
2jzirrn225EvOH8bxKkx/fkXad+1+aKpkkEwpNxkXShBO7chwxlZBo4GuZdEh33/
c87oOkai+Vfpy4AKiWYmYZGw0QKBgQDD14QUNam50L99pxpLRwnF5Xz/KRuX8YdP
YY2bqBrbA9zhvdC0VHlEVK7khLX9vE/I2k11VBtJK0x6uS/1SZ3MHwTbSuR1Wo9M
YWa4sUQfge3Az3noKSjPoOummgx8boM5Fl8RXyLC+JKR8+mP9g0zJIBfwTkVf52T
ASHyqNIIIQKBgHJ0offQKtXJ3Wsjd+ztb/2yFcor4fjx8vBQiIAI4AbanEzLQ9FQ
BthsxqIxpRBCeKMDyHslzHu3z7r+vvgbsvQ4NxCGkuQfgSREIwNGChvIwob8/hav
0FRSCy9d3qdC0/u2YnOgus98qxYp6iyKHhACtULY8iC0bC6qlW9MCDVBAoGAK6P+
3rIGnE2UHl/6UAQIfXziGcoDSByeVmYatDEFqwB1XCh8NXMNgtiMEIgyNdScwtlC
oX6YhfmMFVzm/vXkn/PZlTRfLHd9rzuVNFrsH0lIvcp+E+n4Gix11q5FUgUeYL5H
eQuGJ4RUxQlhZp8h2d+sa6oXGl9Rscxy0CwmgYECgYAlwubStmdRrp4aHYmDCxmk
V5WuAErkn/o4XJGFB+sy4TREIDbqE8TbpIHDTXnIKZyewVOalbzCDjN43AbXNTdN
ZjJWVbZf4XD+We0163Dq5qGGZqHQ0qlMQZzrRnAp5X3yrzgovcAZSN2P5QFC3Vyc
uvv1O7DbPg+Mzzfc6tfL6g==
-----END PRIVATE KEY-----
`;

export const RSA_PKCS1_PRIVATE_KEY_2048 = `-----BEGIN RSA PRIVATE KEY-----
MIIEogIBAAKCAQEAtUvAVTp1dPBqJYiMnwN7n+RhUX538H0J9Q0v1A/ckIfvUn2z
wKSiEet7kuj4hDPIOrpc2l7WF1bGX3Zb47znwCmXcqzxFmIhlKkOy6RelmQVfzrP
vzwdEfyPtE6dSMjGHw6CENCVKoTuhgjQ0ectnpZqSEloMzS//4Ke72qg9k5zb/jL
fk2JrH8Nq7i+RIMlNljADhoLCjINYxnzavO96T/RYHDgOY/jCPK8waCZjH22Pgdk
ADlx4Q/jG7D0UZGroc3OWP3hGoyFncl0Owd3jw0cxO7NlA6ayO8fi8DBQPsZdhct
/Aq8IJ7SdwWuzge3kv0mo9zit7dZwBodVMBS8QIDAQABAoIBAADZFeaC0jKTNCM7
jlEpQc0Q8zG/mOWa3MlvhRAgUwiT3YcqCnA93OUJpXpIZRmE3qcuq2Pul7YEJwP3
4Iy8xmvleJLAiL/77XAIcpF6MffmXTGLMlZQxx/ddG8e7dj9rmvjWZv6RnOsgOtH
KTHi0M7vdsJijIPDzQZFDkOsq3bSIQK8S7KZiCmkVPOgnerrBpw1O0u+vUtJeDNZ
KyvWcZL3Q1sFIPzUD9Ge25+aBrLflhZ1c1zHOC0AYF/FXYSxQ3a69gvxoPCEeEm7
cuTLXq4czGS/L545wTVt66iDt08U1Pdpfdz1y/60r5/g9hY1/C0ELVATAFadU/jq
AfjhPMECgYEA7PxhSRmcmUGaZBqNo7YVYKbVjnVn67b7Ihg0rGGz+JSVyL1T7OD5
0w9smMR/vYuripk/HBmOEbLmsPPBKdo84q659tuRLzh/G8SpMf35F2nftfmiqZJB
MKTcZF0oQTu3IcMZWQaOBrmXRId9/3PO6DpGovlX6cuAColmJmGRsNECgYEAw9eE
FDWpudC/facaS0cJxeV8/ykbl/GHT2GNm6ga2wPc4b3QtFR5RFSu5IS1/bxPyNpN
dVQbSStMerkv9UmdzB8E20rkdVqPTGFmuLFEH4HtwM956Ckoz6DrppoMfG6DORZf
EV8iwviSkfPpj/YNMySAX8E5FX+dkwEh8qjSCCECgYBydKH30CrVyd1rI3fs7W/9
shXKK+H48fLwUIiACOAG2pxMy0PRUAbYbMaiMaUQQnijA8h7Jcx7t8+6/r74G7L0
ODcQhpLkH4EkRCMDRgobyMKG/P4Wr9BUUgsvXd6nQtP7tmJzoLrPfKsWKeosih4Q
ArVC2PIgtGwuqpVvTAg1QQKBgCuj/t6yBpxNlB5f+lAECH184hnKA0gcnlZmGrQx
BasAdVwofDVzDYLYjBCIMjXUnMLZQqF+mIX5jBVc5v715J/z2ZU0Xyx3fa87lTRa
7B9JSL3KfhPp+BosddauRVIFHmC+R3kLhieEVMUJYWafIdnfrGuqFxpfUbHMctAs
JoGBAoGAJcLm0rZnUa6eGh2JgwsZpFeVrgBK5J/6OFyRhQfrMuE0RCA26hPE26SB
w015yCmcnsFTmpW8wg4zeNwG1zU3TWYyVlW2X+Fw/lntNetw6uahhmah0NKpTEGc
60ZwKeV98q84KL3AGUjdj+UBQt1cnLr79Tuw2z4PjM833OrXy+o=
-----END RSA PRIVATE KEY-----
`;

export const RSA_PRIVATE_KEY_1024 = `-----BEGIN PRIVATE KEY-----
MIICeQIBADANBgkqhkiG9w0BAQEFAASCAmMwggJfAgEAAoGBAKnzJ+5c5kp3l87R
WDxEoAAlShhsS9jWjOSVF4xXawBYwjUVu+RSYWCatns3Ovcb2ZFtw/aPjAa1ToU9
Ltl4FeEitMgRY6dBUgei2JCCKlweD5ZVe5n39hjd4HzJD14u5Td2ELKIflICpazA
U2snhiTXNFwt57wXTU9UcnzvSjfPAgMBAAECgYEAlBrUbLTG+JR6VoE3zOXdLeNR
TDFsc96d0EJh0CsKk7XGIW78XECynfaWGpEKMPkzRLqMsV1toRb2A8VLA7fUD/+P
e4Qi/kakxJu0YpgSnxBwjrLy+AstPvHBfuiowpG9qsJWev42MHrigxa8GmSaF9DX
83FGRFW1zA/SGAZNBJECQQDhANpE3tDJe+4OzMisGRQvOO/Ua7p+2p6ia50jpLtb
HrnDzyWQBkE6+rFJ4w/xJ1M1C0mbdQONs2LXV4guybBnAkEAwVy+Fgk2giZmYrag
0wcK7rgaRZUzQsaLpo9khR9tAWnbT1xvLGDRKEIHQlJkKjm9NAV49hCj1pEk1oJn
nDZ8WQJBAMzIGN+7p2zplUX1DeLMRHmiKW08yxTvZpfOt8sb/8Uz1sCnBLnrZ20F
g1wLA5RpRSqu5kRNoHlUPe5d5T0oJZsCQQCTIowuXnJQ1QGByfBUw/4oqoSrQB4S
iNxJMMHPnpsmwTM1j2O1RDLDzIKTj/hSPT9gr21c6EqTgjyi0fYfY0J5AkEAlj+6
EZWMLyBk3mrZNna5zU6MoyvtBsEfgjSUR2Lq5hAZVRSxo1gTTzMctqpIFadIuQCr
Csgu9koQL0cdTuyWjw==
-----END PRIVATE KEY-----
`;

const CERT_VALID_60D_TEMPLATE = `-----BEGIN CERTIFICATE-----
MIIDFTCCAf2gAwIBAgIIW5DS56HEfzgwDQYJKoZIhvcNAQELBQAwIDEeMBwGA1UE
AwwVSG9wZSBUZXN0IFBsYXRmb3JtIENBMB4XDTI2MTIyNzA5MjU0MVoXDTI3MDIy
NTA5MjU0MVowIDEeMBwGA1UEAwwVSG9wZSBUZXN0IFBsYXRmb3JtIENBMIIBIjAN
BgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEAtUvAVTp1dPBqJYiMnwN7n+RhUX53
8H0J9Q0v1A/ckIfvUn2zwKSiEet7kuj4hDPIOrpc2l7WF1bGX3Zb47znwCmXcqzx
FmIhlKkOy6RelmQVfzrPvzwdEfyPtE6dSMjGHw6CENCVKoTuhgjQ0ectnpZqSElo
MzS//4Ke72qg9k5zb/jLfk2JrH8Nq7i+RIMlNljADhoLCjINYxnzavO96T/RYHDg
OY/jCPK8waCZjH22PgdkADlx4Q/jG7D0UZGroc3OWP3hGoyFncl0Owd3jw0cxO7N
lA6ayO8fi8DBQPsZdhct/Aq8IJ7SdwWuzge3kv0mo9zit7dZwBodVMBS8QIDAQAB
o1MwUTAdBgNVHQ4EFgQUMovBx0iPj3w6LPABbwDhk3yRwvYwHwYDVR0jBBgwFoAU
MovBx0iPj3w6LPABbwDhk3yRwvYwDwYDVR0TAQH/BAUwAwEB/zANBgkqhkiG9w0B
AQsFAAOCAQEAnU8F+JofB3ynHhHXoZ42LTfj01dc+ZlnN2Clsnn5yItwUQP+6uIF
lZ2897MYJjZJ6/u/H58vGQ4scXisMqLl1bwpknS2WRosId3Z1/fg8XqsCJu5dfHe
NtctyJiLEMJNrUnN+H6Q3G2lx0B/k9XqarbvjqdWy83yDXMzFQOm4mH1mfgql5px
6+KdIkgdQny2/woUVKRm31s+erey97k8NXB987CgkM4YPCA3mcaDJDheq3c4qBrl
Jz98o/7ApF6fug1VpgX1niK76WCXA0yyP5LReRQHoEaNhx9h8OyN89FERfu5e0yh
xaKgvyC9PADXPTATzWw764XCIhfOHtXziA==
-----END CERTIFICATE-----
`;

const CERT_WARN_30D_18D_TEMPLATE = `-----BEGIN CERTIFICATE-----
MIIDFzCCAf+gAwIBAgIIcTKg9MnotnEwDQYJKoZIhvcNAQELBQAwITEfMB0GA1UE
AwwWSG9wZSBUZXN0IFBsYXRmb3JtIDMwZDAeFw0yNjEyMjcwOTI1NDFaFw0yNzAx
MTQwOTI1NDFaMCExHzAdBgNVBAMMFkhvcGUgVGVzdCBQbGF0Zm9ybSAzMGQwggEi
MA0GCSqGSIb3DQEBAQUAA4IBDwAwggEKAoIBAQC1S8BVOnV08GoliIyfA3uf5GFR
fnfwfQn1DS/UD9yQh+9SfbPApKIR63uS6PiEM8g6ulzaXtYXVsZfdlvjvOfAKZdy
rPEWYiGUqQ7LpF6WZBV/Os+/PB0R/I+0Tp1IyMYfDoIQ0JUqhO6GCNDR5y2elmpI
SWgzNL//gp7vaqD2TnNv+Mt+TYmsfw2ruL5EgyU2WMAOGgsKMg1jGfNq873pP9Fg
cOA5j+MI8rzBoJmMfbY+B2QAOXHhD+MbsPRRkauhzc5Y/eEajIWdyXQ7B3ePDRzE
7s2UDprI7x+LwMFA+xl2Fy38CrwgntJ3Ba7OB7eS/Saj3OK3t1nAGh1UwFLxAgMB
AAGjUzBRMB0GA1UdDgQWBBQyi8HHSI+PfDos8AFvAOGTfJHC9jAfBgNVHSMEGDAW
gBQyi8HHSI+PfDos8AFvAOGTfJHC9jAPBgNVHRMBAf8EBTADAQH/MA0GCSqGSIb3
DQEBCwUAA4IBAQCI4EOz+17HQ8bVecIIifuXlKg2OHt/LlLS8s02EcRco8Nfa1Mx
Qo5veLdAym56er1QdJz6F5Y7W7A2hbryUhX/wkNquy3/Rudj5llgZk2GVp5TpeXs
cPsofhdI4YlqTxjlQeG4Cs+gpQy3Aam7xY88M1r+fk5tvcatLDP5RuWJLuiRsKgq
BmCmIxMT356InkarxIR8fcdAr+6QUCI/VdCXd4e4JV+LLDVuZhVj10+YTscNvLs0
PnpBmaZ3GfwokuUlcUzcUWXKwek8Lx/eBBG9cbMu/THlIl0p7GiJJUkVbQ+RJhki
vla+RAwtbOnBf4lcGm5240BeqghDgPCTYzJN
-----END CERTIFICATE-----
`;

const CERT_WARN_7D_5D_TEMPLATE = `-----BEGIN CERTIFICATE-----
MIIDFTCCAf2gAwIBAgIIESIzRFVmd4gwDQYJKoZIhvcNAQELBQAwIDEeMBwGA1UE
AwwVSG9wZSBUZXN0IFBsYXRmb3JtIDdkMB4XDTI2MTIyNzA5MjU0MVoXDTI3MDEw
MTA5MjU0MVowIDEeMBwGA1UEAwwVSG9wZSBUZXN0IFBsYXRmb3JtIDdkMIIBIjAN
BgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEAtUvAVTp1dPBqJYiMnwN7n+RhUX53
8H0J9Q0v1A/ckIfvUn2zwKSiEet7kuj4hDPIOrpc2l7WF1bGX3Zb47znwCmXcqzx
FmIhlKkOy6RelmQVfzrPvzwdEfyPtE6dSMjGHw6CENCVKoTuhgjQ0ectnpZqSElo
MzS//4Ke72qg9k5zb/jLfk2JrH8Nq7i+RIMlNljADhoLCjINYxnzavO96T/RYHDg
OY/jCPK8waCZjH22PgdkADlx4Q/jG7D0UZGroc3OWP3hGoyFncl0Owd3jw0cxO7N
lA6ayO8fi8DBQPsZdhct/Aq8IJ7SdwWuzge3kv0mo9zit7dZwBodVMBS8QIDAQAB
o1MwUTAdBgNVHQ4EFgQUMovBx0iPj3w6LPABbwDhk3yRwvYwHwYDVR0jBBgwFoAU
MovBx0iPj3w6LPABbwDhk3yRwvYwDwYDVR0TAQH/BAUwAwEB/zANBgkqhkiG9w0B
AQsFAAOCAQEAnA43RcPvhhElrPBZ5m5EFNMeuktxsGHOySS0SSizZUcxctDVJTKU
k2ak6MhVSR3wXbxLniD9Ci/INsAERuhb6RAQFxUh6ZSVODHDyQLUn7dTkefkIemW
S9ncrlgHDiTGazZ05FJY4poJULdnFl3U6YdMIPsh3R/z4lC+wWjuim2jwu8nxdIW
M8kepbkS6BlQBTwDHwd69VFi/35XcXfi9qv9HUBfvV9zKwvSuhk+J9QLDbbcci/h
ktP3bNJZKddPtkInI8eESBd+5wQxWc4ED+oN3lfx1AccCaxHlbcA8AVXfmniwX5v
KbD+wUht3zeKXlSp34K36uqvGKb/LREFWA==
-----END CERTIFICATE-----
`;

const CERT_EXPIRED_TEMPLATE = `-----BEGIN CERTIFICATE-----
MIICuTCCAaGgAwIBAgIJAJmqu8zd7v8AMA0GCSqGSIb3DQEBCwUAMBwxGjAYBgNV
BAMMEUhvcGUgVGVzdCBFeHBpcmVkMB4XDTI2MTExNzA5MjU0N1oXDTI2MTIyNTA5
MjU0N1owHDEaMBgGA1UEAwwRSG9wZSBUZXN0IEV4cGlyZWQwggEiMA0GCSqGSIb3
DQEBAQUAA4IBDwAwggEKAoIBAQCquuX6X4xAroAtJ2kXPa6dL4yBaZ9ML792UB5r
PgyJBna5Bc5l0LaVD/4vLkN7hD/w4kdokssYoOnlt51OoE5hyZsRTJ5hRSw+LdyL
oGXUu/nskFhN7yOclVExLsJ/3O7RhzSAuAFjVB9ZHK6Rbv4t1qLfdEYnrJx/5nvG
yD4LQcJa9meIak+c1HyKKGofVTDRr1PXZ4qk4ptdg+lYKtmxsaAuKdxwvm3gOAwD
Kt/A+XJgiTVCG2LHTVNRAOMjiUWzc76sweTfFLGsh331l+NJzM6jQHGHMBYkGUTp
y872as7yNv9QNBLLRcbh9E1KPP/YS23+uEttWPGxnrr4ew55AgMBAAEwDQYJKoZI
hvcNAQELBQADggEBACEmxkf+sL/ZCJd5DJEuuBJVb7+00P/ma7tTUZvjzFw/ARlR
Klb8K/5mOfnbZmpzMx0gQGtmglqbT8pWLXIrGpDhN8MJP4TcJWnfuKVLC0iI8PDj
2zAaEn5adpY/OmMHImMAVY+5xqoCXj9ebTmk2eSD/4X/DBl1Y1DWWNk/xAGtUZtG
DSWx5N5R0q3RySXzxN+sJAL6XTNwDfjOO+0MNHjMV1aV1LDKbz0yAmDd4xjqvdTR
DeWQaq0RTGc+zhT1rnYnGMc2KLLtCtGRCcZ7MZ34/VDfTAa9OW+UQrOU/4cBY1/N
n4pXwJBRKixCbssNM7rncggQr2AtEvvICpiln/0=
-----END CERTIFICATE-----
`;

// 证书有效期按当前时间动态生成，避免固定 notAfter 随系统日期推移过期导致测试失效。
// 仅替换 X.509 DER 中固定 13 字节的 UTCTime（YYMMDDHHMMSSZ），序列号、公钥、签名等字节保持不变。
const FIXTURE_DAY_MS = 86_400_000;
const FIXTURE_NOW_MS = Date.now();

function fixtureUtcTime(ms: number): string {
  const d = new Date(ms);
  const pad = (n: number): string => String(n).padStart(2, '0');
  return `${pad(d.getUTCFullYear() % 100)}${pad(d.getUTCMonth() + 1)}${pad(d.getUTCDate())}${pad(d.getUTCHours())}${pad(d.getUTCMinutes())}${pad(d.getUTCSeconds())}Z`;
}

function decodeCertTemplate(pem: string): Uint8Array {
  const b64 = pem
    .replace(/-----BEGIN CERTIFICATE-----/g, '')
    .replace(/-----END CERTIFICATE-----/g, '')
    .replace(/\s+/g, '');
  const bin = atob(b64);
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
  return bytes;
}

function encodeCertPem(bytes: Uint8Array): string {
  let bin = '';
  for (let i = 0; i < bytes.length; i++) bin += String.fromCharCode(bytes[i]);
  const b64 = btoa(bin);
  const lines = b64.match(/.{1,64}/g) || [];
  return `-----BEGIN CERTIFICATE-----\n${lines.join('\n')}\n-----END CERTIFICATE-----\n`;
}

function isUtcTimeAt(bytes: Uint8Array, index: number): boolean {
  if (bytes[index + 12] !== 0x5a) return false; // 'Z'
  for (let i = 0; i < 12; i++) {
    const c = bytes[index + i];
    if (c < 0x30 || c > 0x39) return false;
  }
  return true;
}

function certWithValidity(templatePem: string, notBeforeMs: number, notAfterMs: number): string {
  const bytes = decodeCertTemplate(templatePem);
  const replacements = [fixtureUtcTime(notBeforeMs), fixtureUtcTime(notAfterMs)];
  let found = 0;
  for (let i = 0; i <= bytes.length - 13 && found < replacements.length; i++) {
    if (!isUtcTimeAt(bytes, i)) continue;
    const text = replacements[found];
    for (let j = 0; j < 13; j++) bytes[i + j] = text.charCodeAt(j);
    found += 1;
    i += 12;
  }
  if (found !== replacements.length) {
    throw new Error('证书夹具缺少可替换的有效期 UTCTime');
  }
  return encodeCertPem(bytes);
}

export const CERT_VALID_60D = certWithValidity(
  CERT_VALID_60D_TEMPLATE,
  FIXTURE_NOW_MS - FIXTURE_DAY_MS,
  FIXTURE_NOW_MS + 60 * FIXTURE_DAY_MS,
);

export const CERT_WARN_30D_18D = certWithValidity(
  CERT_WARN_30D_18D_TEMPLATE,
  FIXTURE_NOW_MS - FIXTURE_DAY_MS,
  FIXTURE_NOW_MS + 18 * FIXTURE_DAY_MS,
);

export const CERT_WARN_7D_5D = certWithValidity(
  CERT_WARN_7D_5D_TEMPLATE,
  FIXTURE_NOW_MS - FIXTURE_DAY_MS,
  FIXTURE_NOW_MS + 5 * FIXTURE_DAY_MS,
);

export const CERT_EXPIRED = certWithValidity(
  CERT_EXPIRED_TEMPLATE,
  FIXTURE_NOW_MS - 60 * FIXTURE_DAY_MS,
  FIXTURE_NOW_MS - 5 * FIXTURE_DAY_MS,
);
