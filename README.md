# agentnet

Стал ли интернет агентнетом, то есть делают ли сайты в первую очередь для LLM-агентов, а не для людей?

**Нет.** Из 57 040 живых сайтов отдельный текст для агентов нашёлся у 80. Скан от 27 декабря 2026.

## Итоги

Выборка: 99 972 домена, 50 000 из топа [Tranco](https://tranco-list.eu/) и 49 972 случайных из [Common Crawl](https://commoncrawl.org/). Проценты считаются от живых сайтов.

| | Топ | Случайные |
|---|---:|---:|
| Доменов в выборке | 50 000 | 49 972 |
| Живых сайтов | 32 877 | 24 163 |
| **0: запрещает агентов в `robots.txt`** | 2 534 (7,7%) | 727 (3,0%) |
| **1: агенты безразличны** | 23 840 (72,5%) | 19 859 (82,2%) |
| **2: есть что-то для агентов** | 6 415 (19,5%) | 3 568 (14,8%) |
| **3: отдельный текст для агентов** | 88 (0,27%) | 9 (0,04%) |

Уровень 3 проверен поштучно, в таблице он уже без ложных срабатываний. Автоматика нашла 134 домена, без зеркал и редиректов это 116 сайтов. Ложных оказалось 36: автоконвертация HTML, JSON-LD, мусор из шорткодов. Осталось 80 сайтов, или 97 доменов вместе с зеркалами: в таблице считаются домены.

| Признак | Топ | Случайные |
|---|---:|---:|
| `llms.txt` | 5 863 (17,8%) | 3 302 (13,7%) |
| Markdown по `Accept: text/markdown` | 1 363 (4,1%) | 375 (1,6%) |
| MCP server card | 325 (0,99%) | 1 248 (5,2%) |
| API catalog | 428 (1,3%) | 1 256 (5,2%) |
| WebMCP на главной | 46 (0,14%) | 10 (0,04%) |
| `robots.txt` запрещает агентов, которые ходят по запросу человека | 2 535 (7,7%) | 728 (3,0%) |
| `robots.txt` запрещает краулеры для обучения | 4 414 (13,4%) | 1 102 (4,6%) |
| HTTP-отказ на поддельный `ChatGPT-User` | 4 002 (12,2%) | 962 (4,0%) |

## Выводы

- **Для агентов пишут в основном IT-сервисы:** инструменты для разработчиков, AI, крипта. Sentry отвечает агенту «You've hit the web UI. It's HTML meant for humans, not machines», SchedJoules здоровается: «Hello, agent, and welcome». Но это сайты для людей, у которых есть версия для агентов.
- **В топе агентов запрещают в 29 раз чаще, чем пишут для них отдельный текст.**
- **Поддержка агентов у случайных сайтов во многом заслуга платформ, а не владельцев.** Wix сделал 1214 из 1248 MCP-карточек, а Wix, Shopify и SEO-плагины WordPress дают 1678 из 3302 файлов `llms.txt`.
- **Картина устойчива.** Прогон на 30 000 доменов в тот же день дал близкие доли: уровень 3 у 0,33% топа и 0,04% случайных.

<details>
<summary>Все сайты уровня 3</summary>

8theme.com, abratickets.com, agentmail.to, alchemy.com, amplitude.com, anara.com, apify.com, aptlantis.net, assemblyai.com, beehiiv.com, beezy.nl, bird.com, bitdrift.io, cal.com, ckeditor.com, clank.world, cloudflare.com, cloudflarestatus.com, daily.dev, dash0.com, dune.com, dwellir.com, expo.dev, factory.com, fal.ai, farmrio.com.br, firecrawl.dev, formspree.io, geonode.com, getname.pl, goadopt.io, hostinger.com, isabel.eu, jina.ai, koahlabs.com, lesswrong.com, lifelock.norton.com, likuid.com, linktr.ee, londontheatre.co.uk, loop.ru, mintlify.com, mobbin.com, monad.xyz, navattic.com, neon.com, nextjs.org, ngrok.com, nzbfinder.ws, openrouter.ai, opensea.io, pachca.com, pangram.com, photonengine.com, pika.art, pinecone.io, railway.com, readme.com, resend.com, schedjoules.com, secureprivacy.ai, senioreidenkauppa.fi, sentry.io, signalgigs.com, snkrdunk.com, solutiondrivingschool.co.ke, subs.ar, supabase.com, thedecisionlab.com, turkmia.org, ubersuggest.com, umami.is, unpkg.com, usefoil.com, v0.app, vast.ai, vercel.com, workos.com, zan.top, zelcore.io

Спорные: londontheatre.co.uk, mintlify.com, readme.com, turkmia.org.

</details>

## Методика

Главную страницу каждого сайта запрашиваем четыре раза: как браузер, как агент (`ChatGPT-User`), как браузер с `Accept: text/markdown` и ещё раз как браузер для контроля. Плюс `robots.txt`, `llms.txt`, MCP server card и API catalog. Правила `robots.txt` не соблюдаем, но записываем.

Уровень 3 ставится, если в markdown для агента меньше 20% фраз по 4 слова совпадает с текстом HTML.

## Ограничения

- Смотрим только, для кого сделаны сайты. Кто по ним ходит, люди или агенты, скан не показывает.
- Только главные страницы и без выполнения JS. JS-приложения на уровень 3 не проверяются, так что он скорее занижен.
- Живым считается сайт, который ответил браузерному запросу 2xx и не припаркован. Остальные мертвы либо не пустили кравлер. При повторной проверке ожили около 2% сбоев DNS и 15% таймаутов.
- `ChatGPT-User` поддельный. Сайт, который его отбил, настоящего агента мог бы и пустить, поэтому на уровень это не влияет.
- Порог 20% подобран на пилоте из 10 000 доменов. На большой выборке он даёт около трети ложных срабатываний, поэтому без ручной проверки уровню 3 верить нельзя.
- Скан шёл с одного IP, один раз.

## Запуск

```sh
./scripts/sample.sh 50000
cargo run --release -- crawl data/domains.tsv data/out.jsonl.gz 400
cargo run --release -- classify data/out.jsonl.gz data/sites.jsonl
```

На 100 000 доменов уходит около 25 минут и 15 ГБ диска. Tranco обновляется каждый день, поэтому топ будет немного другим.
