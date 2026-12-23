# Patina 账户中心与插件买断测试

服务端源码、账户页面和本地模拟器沿用 Patina 的 [MIT 许可证](../../LICENSE)。仓库只提供配置模板和测试样例。自行部署时请使用自己的数据库、邮件服务和支付沙箱凭据。

[Patina 账户中心](https://patina.ceceliaee.com/account)使用邮箱验证码。新用户在[注册页](https://patina.ceceliaee.com/register)验证邮箱并同意[用户协议](https://patina.ceceliaee.com/terms)和[隐私政策](https://patina.ceceliaee.com/privacy)。已有用户可从[网页登录](https://patina.ceceliaee.com/login)后查看[插件与订单](https://patina.ceceliaee.com/account/services)。现有官方插件和本地追踪均免费，使用它们无需登录。

桌面端注册和登录仅适用于开启调试断言、未启用 `distribution` 且已配置测试地址的构建。发行版会禁用这两个按钮，忽略测试地址，也不会读取测试凭据。

每个付费插件单独买断，同一账户购买一次即可使用，无需续费。当前[测试目录](src/catalog.ts)只提供 0.01 元的 Counter 测试插件（`example.counter`）。本机模拟和支付宝沙箱均不收取真实款项。测试订单不会转为正式授权。

## 在本机试用

安装 Node.js 24.24.0 或更高版本后，在仓库根目录运行以下命令，无需额外依赖。

```powershell
node services/plugin-api/dev/server.ts
```

启动时，[构建脚本](build.ts)会从[账户页源码](web/account.ts)生成浏览器脚本，并将它和静态资源写入已忽略的 `dist/`。修改页面后重启模拟器即可。要单独生成这些文件，在仓库根目录运行 `node services/plugin-api/build.ts`。

打开[本机注册页](http://127.0.0.1:8787/register)，用示例邮箱获取页面显示的模拟验证码。注册后在「插件与订单」选择「购买」，在订单记录中点「确认模拟付款」。核对插件显示「已购买」，再展开订单详情，选择「申请全额退款」并确认。退款成功后可再次购买。关闭进程后，内存中的账户、订单和登录状态失效。

符合条件的调试版默认连接账户中心沙箱。如果按钮置灰，先核对[构建条件和地址解析](../../apps/patina/src/plugin_account.rs)。编译时将 `PATINA_PLUGIN_API_ORIGIN` 显式设为空串会禁用沙箱，运行时设置地址也无法开启。使用默认构建切换到本机模拟器时，在启动调试版常驻进程的 PowerShell 中设置本次进程的环境变量。

```powershell
$env:PATINA_PLUGIN_API_ORIGIN = 'http://127.0.0.1:8787'
```

在「插件 → 插件设置 → 账户」测试以下流程。

- **注册**。点「注册」打开浏览器，验证邮箱并同意协议，选择「注册并登录 Patina」。网页提示已登录本机后，切回 Patina 即可看到脱敏邮箱。等待期间可以关闭「插件设置」。若已取消、超过 15 分钟或回跳失败，先确认网页注册结果。已注册的账户可直接在桌面端登录。
- **登录**。已有用户在 Patina 内输入邮箱和六位验证码。本机模拟器会自动填入桌面登录码。只有模拟器会返回验证码。
- **管理**。点「管理」直接进入网页「个人资料」。如果浏览器已登录其他账户，先确认切换。更换邮箱需依次验证原邮箱和新邮箱，订单和已购插件保留。点「插件与订单」可购买插件、查看订单详情和申请退款。
- **返回**。从桌面端进入注册或管理页面后，点「返回 Patina」可请求打开主窗口。返回链接限本机单次使用。网页提示手动切换时，直接切回 Patina 即可。

付款或退款后，切回 Patina 的「插件设置」或重新打开它，桌面端会联网刷新已购插件。使用[声明需要购买的测试插件](../../plugins/examples/counter/README.md#构建与安装)时，退出桌面账户应暂停面板和后台任务。用购买了该插件的账户重新登录后，原先启用的插件应可继续使用。调试版仅允许本机回环地址作为运行时覆盖，结束后可用 `Remove-Item Env:PATINA_PLUGIN_API_ORIGIN` 清除当前进程设置。

## 支付宝沙箱

已有本地配置时，对照[配置模板](wrangler.jsonc)更新 `main`、`build` 和 `assets.directory`。入口为 `src/index.ts`。Wrangler 在打包前运行 `node build.ts`，静态资源目录为 `./dist`。保留本机原有的域名、数据库和密钥绑定。

提交前按[仓库说明](../../CONTRIBUTING.md#43-write-clear-commits)安装密钥扫描钩子。仓库只保留带占位地址和数据库 ID 的 `wrangler.jsonc`。本地部署配置、密钥、数据库备份、订单与用户导出文件均应留在仓库之外或本机的忽略目录中。只有建表和升级脚本放入 `migrations/`，按 `0001_accounts.sql` 的格式命名。密钥保存在 [Workers Secrets](https://developers.cloudflare.com/workers/configuration/secrets/) 中。

[Worker 入口](src/index.ts)只接受 `sandbox`，仅连接[支付宝网页应用收款沙箱](https://aipay.alipay.com/docs/vibe-pay/ai-web-app-payment-qianyi/ai-web-app-payment-integration-guide.md)。本地模拟器单独运行，不能以修改线上环境变量的方式启用模拟付款。正式收款没有实现。

1. 准备独立测试域名和全新的 D1 库 `patina-plugin-purchases-sandbox`。复制 [wrangler.jsonc](wrangler.jsonc) 为本目录下已忽略的 `wrangler.local.jsonc`，使用测试库 ID。将 `routes[0].pattern` 改为域名，将 `PUBLIC_ORIGIN` 设为同一域名的 HTTPS 源地址，不带路径或结尾斜线。[静态页面](public/_redirects)与 `/v1/` 接口共用该域名。官网首页上线前，根路径临时跳转至 `/account`。示例的域名和库 ID 不能用于上线。
2. 发布 Worker **之前**，核对绑定 `DB` 的实际数据库 ID 确属专用沙箱。按[密钥和部署检查](#密钥和部署检查)配置密钥，再按[数据库初始化与升级](#数据库初始化与升级)准备表结构和沙箱标记。
3. 异步通知地址由 `PUBLIC_ORIGIN` 和 `/v1/alipay/notify` 组成。支付完成返回 `/account/services`。只有验签通过并匹配订单的通知或查单结果才能授予对应插件的使用权。若未确认到账，可在「插件与订单」选择「核对支付状态」。
4. 桌面调试版默认使用 `https://patina.ceceliaee.com`。需要其他测试域名时，在编译前将 `PATINA_PLUGIN_API_ORIGIN` 设为对应的 HTTPS 源地址，显式空值会禁用登录和注册。启动时将 `PATINA_PROFILE_PARENT` 指向已创建的独立测试目录。域名切换后，用原邮箱重新登录。测试账户和数据库仅用于沙箱，不与未来的正式服务共用。

**可选的旧域名转接**。若仍需接收旧域名的桌面请求，在本地配置的 `routes` 末尾增加第二个自定义域名 `account.ceceliaee.com`，把 `vars.LEGACY_ORIGIN` 和检查用的 `PATINA_SANDBOX_LEGACY_ORIGIN` 均设为 `https://account.ceceliaee.com`。该路由不迁移任何账户或订单。测试买断请使用更新后的开发版和新库中的测试账户。

检查新域名时，`GET /v1/info` 应返回 200 和 `mode: "sandbox"`，匿名访问 `GET /v1/me` 应返回 401。`ready` 仅表示支付宝沙箱配置是否齐全，未配置支付时仍可注册、登录和管理账户。

### 密钥和部署检查

将下面的值分别保存到沙箱 Worker 的 [Secrets](https://developers.cloudflare.com/workers/configuration/secrets/)。模板中的 `secrets.required` 只声明名称。不要把值写入配置、命令行参数、桌面端、仓库、日志或聊天。

| 配置项 | 用途 |
| --- | --- |
| `AUTH_SECRET` | 独立生成的高熵随机密钥，建议至少 32 个随机字节再编码。用于验证码摘要、限流标识和网页会话校验 |
| `EMAIL_ENCRYPTION_KEY` | 独立生成 32 个随机字节，编码为 43 位无填充 Base64URL。用于 AES-256-GCM 加密邮箱 |
| `EMAIL_INDEX_KEY` | 另行生成 32 个随机字节，编码同上。用于 HMAC-SHA-256 邮箱索引 |
| `MAIL_FROM`、`RESEND_API_KEY` | [Resend 邮件接口](https://resend.com/docs/api-reference/emails/send-email)的已验证发件地址和发送密钥，用于验证码和可选的安全提醒 |
| `ALIPAY_APP_ID`、`ALIPAY_SELLER_ID` | 沙箱应用 ID 和收款方 ID |
| `ALIPAY_PRIVATE_KEY`、`ALIPAY_PUBLIC_KEY` | 沙箱应用私钥 PKCS#8 和支付宝沙箱公钥 SPKI，使用 RSA2 公钥模式，至少 2048 位 |
| `TURNSTILE_SECRET_KEY` | 可选的网页安全验证密钥，需配合公开站点标识 |
| `SECURITY_ALERT_TO` | 可选的安全提醒收件地址，只存入 Worker Secret |

本机模拟器在内存中生成独立临时密钥。沙箱和未来的正式环境必须分开使用 Worker、域名、D1、密钥及备份。当前入口拒绝正式模式。三把账户密钥不可复用。将原始密钥备份在访问受限的密钥管理器中，与数据库备份分开保存。

从 Cloudflare 控制台独立核实新测试库 ID 和源站，分别设置到本次进程的 `PATINA_SANDBOX_DATABASE_ID`、`PATINA_SANDBOX_ORIGIN`。在本目录执行 `npm run check:sandbox`。它离线核对 `wrangler.local.jsonc` 的库、域名、入口、限流、定时任务、日志开关和密钥声明。使用标准 JSON，按模板和下文配置可选项。检查失败时先核对绑定。不要开启请求体、请求头或调用跟踪，也不要在调试输出中打印邮箱、验证码和令牌。

沙箱接口和定时任务都会[核对环境](src/database.ts)，检查沙箱模式、HTTPS 源地址、数据库标记、买断订单索引与邮箱密钥指纹。首次访问仅允许在已标记的空沙箱绑定指纹。绑定不符时停止处理并核对配置。不要清空指纹或直接覆盖密钥。轮换邮箱密钥前需另行安排解密、重建索引和重新加密。

### 数据库初始化与升级

[通用初始化](migrations/0001_accounts.sql)包含账户、验证码、限流、会话、一次性授权、订单和订单请求关联表。本机模拟器只执行这一份。[沙箱配置](migrations/0002_sandbox.sql)只给专用测试库添加环境标记，禁止在正式库或共用库执行。

**买断版使用独立空库**。按顺序执行 `0001` 和 `0002`。旧套餐库不兼容，不迁移旧订单，不在原库重跑脚本、清空数据或手工补索引。保留原 Worker 版本、原库和对应的密钥备份，回退时须一起切回。

部署前检查 `PRAGMA index_list(orders)` 包含唯一索引 `one_plugin_purchase`，`PRAGMA foreign_key_check` 不返回记录，`SELECT mode FROM plugin_environment WHERE id=1` 返回 `sandbox`。任何一项不符都应先停止部署、核对绑定。

### 发信额度与异常提醒

[边缘限流](src/protection.ts)在访问 D1 前按来源 IP 摘要分别限制发信、身份验证、订单和一般请求，每分钟上限依次为 12、40、60 和 120 次。支付通知单独计数。[Workers 限流](https://developers.cloudflare.com/workers/runtime-apis/bindings/rate-limit/)按节点近似计数，跨节点的业务限额仍由 D1 执行。

[发信预算](src/mail-budget.ts)按 UTC 自然日和自然月同时计数，发送失败也占额度。默认每日 100 次、每月 3,000 次。注册请求为其他用途预留日额度的 20%，登录预留 10%，安全提醒预留 6%，更换邮箱与注销可以使用余量。月末同样按一天的额度计算预留量。达到任一上限时暂停相应用途的发送。

扩容时先核对 [Resend 账户额度](https://resend.com/docs/api-reference/rate-limit)和其他应用的占用，再把 `vars.MAIL_DAILY_LIMIT`、`vars.MAIL_MONTHLY_LIMIT` 设为新的十进制字符串。检查进程独立设置等值的 `PATINA_MAIL_DAILY_LIMIT`、`PATINA_MAIL_MONTHLY_LIMIT`。日额度至少 10，月额度不低于日额度，两者最多九位。调整总量不会放宽单邮箱和单来源限制。

[Turnstile](https://developers.cloudflare.com/turnstile/get-started/server-side-validation/) 默认关闭。启用时限制站点域名，在 `vars.TURNSTILE_SITE_KEY` 和检查进程的 `PATINA_TURNSTILE_SITE_KEY` 填入公开站点标识，在 `secrets.required` 末尾添加 `TURNSTILE_SECRET_KEY` 并单独配置密钥。同一来源 10 分钟内第 4 次及之后请求网页登录或注册验证码，需通过服务端校验。仅配置一项会阻止网页发码。桌面登录和支付宝通知不显示网页验证。

配置 `SECURITY_ALERT_TO` 后，定时任务每 10 分钟检查一次[汇总计数](src/signals.ts)。发信日或月额度达到 70%，或拒绝登录、限流、支付通知、查单和服务错误达到阈值时，发送不含用户标识的摘要。每小时最多尝试一次，24 小时内最多四次，计入发信预算。邮件通道或额度不可用时可能收不到提醒。

部署前另行核对管理员的[双重验证](https://developers.cloudflare.com/fundamentals/user-profiles/2fa/)、访问权限和[预算提醒](https://developers.cloudflare.com/billing/manage/budget-alerts/)。预算提醒不会自动停止计费。若配置站点防火墙，确保桌面接口和支付通知可以收到预期的接口响应。

## 数据与会话

[服务端](src/api.ts)只为 Patina 提供服务。商品目录决定插件 ID、名称和金额。每个插件使用固定的 `plugin:<插件 ID>` 作为商品标识。不要将同一标识重新分配给其他插件。其他产品应使用独立域名、Worker、数据库和密钥，避免共用账户、会话和注销范围。

[账户表](migrations/0001_accounts.sql)保存随机 ID、邮箱密文、独立的 HMAC 索引和注册时间。[邮箱加密](src/privacy.ts)采用 AES-256-GCM，每次使用新的随机向量，密文绑定账户 ID 和索引。验证码表使用邮箱索引和摘要。注册、网页登录和桌面登录的验证码按用途和产品区分，更换邮箱与注销的验证绑定当前浏览器会话。注册、登录和验证新邮箱共用每分钟一次的发送限额，验证原邮箱和注销共用另一组限额。每个邮箱合计每小时最多 5 次。每个来源 IP 在 10 分钟内最多请求 10 次注册或登录验证码，包含重试。验证码 5 分钟有效，错误尝试 5 次后失效。每日清理过期验证码、会话、授权和限流记录。

浏览器会话有效 7 天，桌面会话有效 30 天。网页侧栏的「退出登录」只撤销当前浏览器会话。桌面退出先清除本机 Windows 凭据，再尝试撤销当前桌面会话。无法保存新凭据时，桌面端会尝试撤销新会话。网页「个人资料」中的「全部退出」会撤销该 Patina 账户在所有设备上的会话、待用验证码和未兑换授权。在已登录的桌面端打开「插件设置」，或在设置打开时切回窗口，可联网刷新。

桌面端发起注册时只监听 `127.0.0.1` 的临时端口。服务端签发的注册授权有效 2 分钟，只有持有本机原始凭据和回跳授权的一方才能兑换。点「管理」时，桌面端申请有效期 1 分钟的一次性票据，网页在同源请求中兑换会话。两类链接都通过网址片段传参，网页读取后立即清除。桌面令牌不会进入网址。若管理链接失效，请在 Patina 中重新点「管理」。「返回 Patina」使用单独的本机随机凭据，仅能请求显示主窗口。

网页从 `GET /v1/me` 取得当前会话标识，查看订单、支付、更换邮箱、退出和注销时通过 `X-Patina-Session` 发回。其他标签页换号后，旧页面须重新连接并核对邮箱。

### 下单和退款

[订单唯一索引](migrations/0001_accounts.sql)按用户、环境和商品（`user_id`、`mode`、`sku`）限制待付和已付订单，两种状态合计最多一笔。不同用户可分别购买同一插件。同一用户在本机模拟和支付宝沙箱的订单与权益互不通用。

「继续付款」复用待付订单。重复购买已购插件直接返回已付订单。交易关闭或确认全额退款后，原订单转为 `closed`，此时可重新购买。[下单请求](src/orders.ts)的标识始终绑定原订单，重购须用新标识。网页显示全部待付和已付订单，以及最近 20 笔已关闭订单。

服务端按北京时间读取验签后的付款通知 `gmt_payment`。如果[查单](https://aipay.alipay.com/docs/subscribe/api-list/other-basic-interfaces/alipay-trade-query.html)先确认成功，暂用 `send_pay_date` 的打款时间。首条有效的成功通知可以将它校正到更早的付款时间。缺少有效时间时暂不授权。

[退款](src/refunds.ts)仅允许登录网页的订单所有者在付款起 7 × 24 小时内发起，达到截止时刻即停止受理。只有查单结果时，暂取创建时间和打款时间中的较早者计算截止时间。实际可退状态和期限还受[支付宝退款规则与签约条件](https://aipay.alipay.com/docs/subscribe/api-list/other-basic-interfaces/alipay-trade-refund.html)限制。仅支持整笔全额退款。同一订单始终使用同一个退款请求号。超时后先[查询退款结果](https://aipay.alipay.com/docs/vibe-pay/ai-web-app-payment-qianyi/api-list/alipay-trade-fastpay-refund-query.html)，未确认时保留授权。超过申请期限仍处理已确认的交易关闭或全额退款。

[定时查单](src/reconciliation.ts)每 10 分钟最多检查 4 笔，覆盖创建后 3 分钟至 24 小时的待付订单和最近 24 小时内申请、尚未确认的退款。定时任务只查询，不主动发起退款。窗口外或多次无法确认的订单需人工核对。

`GET /v1/me` 返回 `ownedPlugins`。[桌面端](../../docs/architecture.md#插件账户与服务)按已购买的插件 ID 判断能否运行，离线时沿用最近一次成功同步的结果，最迟在桌面登录会话到期时暂停付费插件。重新登录原账户无需再次购买。需要联网授权的接口须按当前会话和插件 ID 复核，例如 `GET /v1/service/access?pluginId=example.counter`。退款后仅撤销对应插件，其他插件不受影响。

### 注销与数据保留

退出登录会保留账户与订单。要永久注销，在账户中心选择「注销账户」，获取注销专用验证码，核对邮箱并确认删除。只允许发起操作的网页会话完成验证。注销会在一个事务内清除 Patina 账户、验证码、会话、一次性授权、测试订单、订单关联及直接关联账户的限流记录，剩余权益随即失效。重新注册会分配新 ID。若结果不明，先重新连接检查原会话，核实结果后再决定是否重新注册。

本机活动记录不受影响。桌面端下次联网核对时撤销本地登录状态。来源 IP、更换邮箱和管理票据的摘要限流计数及总发送计数按原期限清理。邮件投递需要将邮箱及正文发送给 [Resend](https://resend.com/security/gdpr/)。注销不会清除收件箱、邮件服务商或支付宝的记录。[D1 历史恢复点](https://developers.cloudflare.com/d1/reference/time-travel/)在保留期内可能含有旧数据。

恢复时保持服务隔离，验证密钥指纹，撤销恢复点中的会话、验证码和未使用的授权。核对并重新执行恢复点以后的删除请求，复核支付、退款与已购插件后再恢复访问。[离线恢复演练](test/restore.test.ts)使用合成数据，不能替代实际沙箱的恢复验证。

## 验证

从仓库根目录按[开发依赖说明](../../CONTRIBUTING.md#34-install-dependencies)安装依赖，运行 `pnpm --dir tools/typescript run check:types`。服务端与测试使用 Node 类型，账户页面单独按浏览器环境检查。两者都启用严格模式。

在仓库根目录执行离线测试。测试使用临时 SQLite、临时密钥和模拟外部响应，涵盖沙箱绑定、限流与发信预算、登录和注销、支付验签、独立买断、退款边界、定时查单和数据恢复。

```powershell
node --test --test-isolation=none services/plugin-api/test/*.test.ts
```

安装 Wrangler 4 后，可在本目录进行本地检查。第一条仅打包，第二条仅用于全新的本机沙箱数据库。

```powershell
wrangler deploy --dry-run
wrangler d1 migrations apply DB --local
```

### 在线沙箱验收

1. 登录测试账户，确认页面标有「支付宝沙箱 · 不扣款」。创建 0.01 元测试订单，在收银台核对插件和订单号。待付款时不得获得授权，「继续付款」应复用原单。
2. 从[支付宝开放平台](https://open.alipay.com/develop/sandbox/app)进入「沙箱账号 → 买家信息」。收银台要求支付密码时使用模拟买家的支付密码。如需扫码，只使用「沙箱工具」提供的支付宝客户端沙箱版。遇到[沙箱登录繁忙](https://aipay.alipay.com/article/3655)时先查单，保留未确认的订单。
3. 付款后在「插件与订单」点「刷新」。要单独验证异步入账，应在创建订单的前三分钟内、不主动查单时确认变为已支付。自动查单也可能入账，浏览器跳转本身不证明付款成功。
4. 点「核对支付状态」。重复查单不得新增订单或重复授权。切回 Patina 的「插件设置」，确认已购买的测试插件可以使用，免费插件不受影响。
5. 在退款期限内申请全额退款。确认对应订单已关闭，桌面端联网刷新后只暂停该插件，其他已购插件仍可用。没有相应应用和授权时只运行本地测试。
