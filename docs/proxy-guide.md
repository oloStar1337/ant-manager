# Как устроена работа Antigravity через прокси (`127.0.0.1:2080`)

Эта памятка описывает всю схему работы Antigravity через локальный прокси **Throne** (`127.0.0.1:2080`) без включения режима TUN и без глобальных переменных среды Windows.

---

## 1. Два процесса, два механизма прокси

Antigravity состоит из двух основных компонентов, которые настраиваются по-разному:

1. **`Antigravity.exe` (Electron / Chromium)** — окно, интерфейс и webview.
   * Понимает флаги командной строки Chromium:
     ```text
     --proxy-server="http://127.0.0.1:2080" --proxy-bypass-list="<local>;127.0.0.1;localhost;::1"
     ```
   * Список исключений (`--proxy-bypass-list`) обязателен: интерфейс работает через локальный сервер на `127.0.0.1`, и без исключения приложение попытается открыть само себя через внешний прокси.

2. **`language_server.exe` (Go-бэкенд в `resources\bin\language_server.exe`)** — отвечает за ИИ-запросы, авторизацию OAuth и связь с серверами Google (`daily-cloudcode-pa.googleapis.com`, `generativelanguage.googleapis.com` и др.).
   * **Игнорирует** флаг `--proxy-server` от Chromium.
   * Читает стандартные переменные окружения: `HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY`, `AGY_LLM_GATEWAY_PROXY_URL` и `NO_PROXY`.
   * При запуске Electron передаёт их в `language_server.exe` (`const env = { ...process.env, ...loginShellEnv };` в `resources\app.asar`).

---

## 2. Как работает прокси-лончер

Чтобы не засорять глобальные переменные Windows (и не ломать `git`, `pip`, `curl` и другие утилиты, когда Throne выключен), используется изолированный скрипт запуска:

* **Скрипт:** `%USERPROFILE%\.gemini\antigravity\launch_proxy.vbs` (лежит в папке профиля `.gemini\antigravity`, поэтому не стирается при обновлениях Antigravity).
* **Ярлыки:**
  * Рабочий стол: `%USERPROFILE%\Desktop\Antigravity (Proxy).lnk`
  * Меню «Пуск»: `%APPDATA%\Microsoft\Windows\Start Menu\Programs\Antigravity.lnk`

> **Примечание:** Сам **Ant Manager** при запуске профиля с настроенным прокси задаёт эти же флаги и переменные окружения автоматически и изолированно для процесса — отдельные `.vbs`-скрипты и ярлыки вручную создавать не требуется. Ручная схема ниже полезна как справка о том, как устроена маршрутизация под капотом.

### Что делает `launch_proxy.vbs` при каждом запуске:
1. Очищает устаревшую переменную `AG_LS_PROXY`.
2. Задаёт **только для текущего процесса** (в памяти, без записи в реестр Windows):
   * `HTTP_PROXY`, `HTTPS_PROXY`, `http_proxy`, `https_proxy`, `AGY_LLM_GATEWAY_PROXY_URL` $\rightarrow$ `http://127.0.0.1:2080`
   * `ALL_PROXY`, `all_proxy` $\rightarrow$ `socks5://127.0.0.1:2080`
3. Объединяет `localhost,127.0.0.1,::1` с существующим `NO_PROXY` без дубликатов.
4. Проверяет через WMI, не висит ли в памяти уже запущенный непроксированный `Antigravity.exe` (если висит — выводит предупреждение).
5. Запускает `Antigravity.exe` с флагами `--proxy-server` и `--proxy-bypass-list`.

### Как трафик проходит через Throne:
* **Throne (`ThroneCore.exe`)** постоянно слушает порт `127.0.0.1:2080` (`inbound/mixed`), даже когда **Режим TUN выключен**.
* **Важно про профиль маршрутизации `Only Apps`:** в этом профиле выход по умолчанию — `direct`, а в правиле `Simple Process Name Proxy` перечислены `Antigravity.exe`, `language_server.exe`, `chrome.exe`, `Telegram.exe` (и при желании `Discord.exe`). Поэтому даже при выключенном TUN запросы от `language_server.exe` на `127.0.0.1:2080` распознаются Throne по имени процесса и уходят в VLESS-туннель (`outbound/vless[proxy]`).

---

## 3. Почему прокси может «сломаться» (4 главные причины)

| Причина | Что происходит | Как лечится |
|---|---|---|
| **1. Запуск от имени администратора (`~ RUNASADMIN`)** | Если на `Antigravity.exe` стоит совместимость «Запускать от имени администратора», при запуске из обычного `wscript.exe` срабатывает UAC. **Windows сбрасывает все переменные окружения скрипта** — остаётся `--proxy-server`, но `HTTP_PROXY`/`HTTPS_PROXY` не доходят до `language_server.exe`. | Не ставить «Запуск от имени администратора» на `Antigravity.exe`. |
| **2. Автообновление и `requestSingleInstanceLock()`** | Установщик обновлений перезаписывает ярлык в меню «Пуск» на прямой `Antigravity.exe` и сам запускает клиент без прокси. Из-за блокировки второго экземпляра в Electron любой повторный клик по `Antigravity (Proxy).lnk` просто открывает старое непроксированное окно. | Полностью закрыть Antigravity (проверить трей возле часов и Диспетчер задач) и запустить заново с `Antigravity (Proxy).lnk`. При необходимости — заново поправить ярлык в «Пуск». |
| **3. Проверка региона аккаунта (патчер)** | Google иногда проверяет региональный статус самого аккаунта на стороне клиента. После обновления Antigravity патчи на `language_server.exe` слетают. | Повторно пропатчить на вкладке «Патчер» в Ant Manager после обновления. |
| **4. Внутренние транспорты с `Proxy: nil`** | Отдельные второстепенные модули внутри `language_server.exe` (`remotecontrol` v1 и телеметрия `clearcut`) в Go-коде явно задают `Proxy: nil`. | На основной чат и API-запросы не влияет; при желании отключить Remote Control можно параметром `"remoteControlEnabled": false` в `%USERPROFILE%\.gemini\config\config.json`. |

---

## 4. Как быстро проверить, что всё работает через прокси

Выполнить в PowerShell:

```powershell
# 1. Проверить, что TUN выключен (опционально)
Get-NetAdapter -Name "throne-tun" -ErrorAction SilentlyContinue | Select-Object Name, Status

# 2. Проверить, что Antigravity.exe запущен с --proxy-server
Get-CimInstance Win32_Process -Filter "Name='Antigravity.exe'" |
    Where-Object { $_.CommandLine -notmatch '--type=|--import=' } |
    Select-Object ProcessId, CommandLine

# 3. Проверить сокеты language_server.exe (должны идти на 127.0.0.1:2080, а не на *:443)
$ls = Get-Process language_server -ErrorAction SilentlyContinue
if ($ls) {
    Get-NetTCPConnection -OwningProcess $ls.Id |
        Where-Object { $_.State -eq 'Established' } |
        Select-Object LocalPort, RemoteAddress, RemotePort | Sort-Object RemotePort
}
```

При сбросе настроек после крупного обновления Antigravity откройте вкладку «Патчер» в Ant Manager (или дождитесь срабатывания сторожа патчей) и повторно примените патч для `language_server.exe`.
