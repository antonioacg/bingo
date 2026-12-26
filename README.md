# Bingo

Bingo de 75 e 90 bolas para jogar em família. O anfitrião usa o app no iPhone; os convidados entram pelo navegador, só com o nome.

- `core/`: o jogo em Rust, compilado para `web/bingo.wasm` (regras, cartelas, criptografia, eventos assinados, reconexão, leitura da foto).
- `server/`: o orquestrador. Cria salas, dá o número da sala e repassa mensagens cifradas. Não conhece o jogo e não guarda nada.
- `web/`: telas do anfitrião, do convidado e da TV, e as vozes.
- `ios/`: casca em Swift com câmera, voz, impressão e Chromecast.
- `Dockerfile`, `chart/`: o orquestrador em contêiner e o chart Helm.
- `e2e/`: testes no Chromium e no WebKit (na primeira vez: `npm i && PLAYWRIGHT_BROWSERS_PATH=0 npx playwright install chromium webkit`).

```sh
./build.sh serve                          # orquestrador e páginas na porta 8787
./build.sh ios http://IP_DO_MAC:8787      # build/Bingo.ipa, sem assinatura, para o AltStore
./build.sh test                           # todos os testes
ios/build.sh sim http://127.0.0.1:8787    # versão para o simulador
```

A TV pode mostrar o jogo de dois jeitos:

- Sem registro no Google: o iPhone desenha o painel e manda uma imagem a cada mudança ao receiver padrão do Cast.
- Com registro: `CAST_APP=114CC632 ./build.sh ios ENDEREÇO` (o código é público e aponta para `https://bingo.net.aac.gd/tv`). O Chromecast abre `ENDEREÇO/tv` e o iPhone manda cada mudança direto a ela.

A página inicial pode ser instalada na tela de início e, depois da primeira vez, abre sem rede. Dela se entra em uma sala ou se comanda o jogo.
No navegador não há Chromecast nem foto de cartela. Para convidar quem está fora de casa, o anfitrião abre o link com passe (`https://…/enter#?t=passe`) no navegador ou o escaneia na página inicial.

## Roadmap

- Chromecast Audio: a voz do sorteio em uma caixa de som, sem tela.
- Android TV.
- Foto da cartela de papel também no navegador.
- Pacotes de extensão com animações para certas bolas, como os dois patinhos do 22.

## Kubernetes

Cada envio à `main` que passa nos testes publica a imagem e o chart com a mesma versão, `0.1.<rodada>`:

- `oci://ghcr.io/antonioacg/charts/bingo`
- `ghcr.io/antonioacg/bingo` (amd64 e arm64)

No Flux, `semver` segue a versão mais nova:

```yaml
apiVersion: source.toolkit.fluxcd.io/v1
kind: OCIRepository
metadata:
  name: bingo
spec:
  interval: 10m
  url: oci://ghcr.io/antonioacg/charts/bingo
  ref:
    semver: 0.x
  layerSelector:
    mediaType: application/vnd.cncf.helm.chart.content.v1.tar+gzip
    operation: copy
---
apiVersion: helm.toolkit.fluxcd.io/v2
kind: HelmRelease
metadata:
  name: bingo
spec:
  interval: 30m
  chartRef:
    kind: OCIRepository
    name: bingo
  values:
    route:
      enabled: true
      hostnames: [bingo.example.com]
      parentRefs: [{name: gateway}]
```

Roda uma cópia só, porque as salas ficam na memória. Numa atualização os celulares reconectam sozinhos e a partida continua: ela mora no iPhone do anfitrião.

## Convidados de fora, com prazo

O servidor não pede senha. Para abri-lo na internet, a entrada (o gateway) deve exigir em tudo, menos em `/enter`, um passe JWT assinado com `exp`, no cookie `bingo_guest` ou em `Authorization: Bearer`.

- O anfitrião cola `https://ENDEREÇO/enter#?t=PASSE` na aba Sala, e os convites passam a ser `https://ENDEREÇO/enter#SALA?t=PASSE`.
- `/enter` é uma página da entrada: grava o cookie e segue para `/` com o mesmo `#`.
- O servidor só lê o `exp`, para encerrar as conexões que ainda estiverem abertas quando o passe vence. Quem confere a assinatura é a entrada.
