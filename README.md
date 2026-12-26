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

O Chromecast abre a página `https://bingo.net.aac.gd/tv`, o endereço do nosso registro no Google (`114CC632`, um código público), e o iPhone manda cada mudança direto a ela, cerca de 2,4 KB. A TV precisa alcançar esse endereço e, enquanto o registro não for publicado no Google, estar cadastrada como aparelho de teste. A TV fica com a versão da página que abriu: depois de uma atualização, pare a transmissão e conecte de novo.

## O jogo

- **Prêmios:** linha ou coluna, diagonal (opcional) e cartela cheia. Quem fecha na mesma bola divide o prêmio.
- **Sorteio:** pelo app, manual ou automático, ou com um globo de verdade. O globo só pode ser escolhido antes da primeira bola.
- **Configurações:** mudam entre as partidas e até sair a primeira bola. O app lembra as últimas.
- **Marcar sozinho e Bingo automático:** o anfitrião escolhe, e vale para todos os celulares. Cartelas de papel são sempre conferidas por ele.
- **Voz:** letra, alfabeto fonético ou palavras brasileiras ("G de gato"), ou nenhuma, para o anfitrião cantar. Os áudios saem de `tools/voice.py`, com a voz "cadu" do Piper (CC0).
- **Sair do app:** o iOS congela o Bingo em segundos. O sorteio para, os convidados reconectam na volta e a partida continua. Se o iOS fechar o app, ele reabre na mesma sala, por até 12 horas, e procura a TV que estava ligada.

As cartelas do celular e as de papel usam a mesma numeração da sala. O formato do código diz de que sistema ele é, e um sistema não aceita as cartelas do outro:

| Sistema | Código | QR Code | Chance de adivinhar um código |
|---|---|---|---|
| Curto (padrão) | `14-407`: cartela 14 e três dígitos de conferência (final par, 75 bolas; ímpar, 90) | `BINGO:14-407-9SX02` | 1 em 500 |
| Longo | `0000E-9SX02` | `BINGO:0000E-9SX02` | 1 em 33 milhões |

O QR Code leva sempre a conferência completa. Trocar de sistema não muda os números das cartelas, só o código.

## Instalação

No iPhone, o app é assinado com uma conta Apple gratuita e vale 7 dias. Depois disso é preciso assinar e instalar de novo.

A página inicial pode ser instalada na tela de início e, depois da primeira vez, abre sem rede. Dela se entra em uma sala ou se comanda o jogo.
No navegador não há Chromecast nem foto de cartela.

## Roadmap

### Falta testar em aparelhos de verdade

- A TV volta a acompanhar o jogo depois de sair do app e voltar, ou de fechar e reabrir o app, e o protetor de tela não aparece.
- QR Code da TV lido de longe.
- Cartela impressa em papel, conferida pelo QR Code e pelo código digitado; foto de uma cartela qualquer.
- Voz, tela bloqueada e a página instalada na tela de início.
- Convidado de fora de casa, com passe e prazo.

### Antes de jogar em outra casa

A página da TV fica na rede interna e o registro no Google é de teste. Para um Chromecast de fora mostrar o jogo:

- Cadastrar esse Chromecast no console do Google, ou publicar o registro, o que libera todos os aparelhos.
- Deixar `/tv` e os arquivos dela saírem da entrada sem passe: o Chromecast não tem como apresentar um.

### Ideias

- **Jogar em casa sem o servidor público:** o iPhone do anfitrião entrega a página, apresenta os aparelhos e repassa as mensagens no mesmo Wi-Fi; o servidor fica de reserva e para quem está longe. A TV é a exceção: o Google a faz abrir sempre o endereço registrado.
- **Sortear com o app em segundo plano:** o iOS 26 deixa uma tarefa continuar, com um aviso visível, e pode encerrá-la quando quiser.
- **Chromecast Audio e caixas de som:** a voz do sorteio, sem tela. É preciso marcar no console a opção para aparelhos só de áudio, e a página da TV, que hoje não fala, tocar os áudios de `voice/`. O Google recomenda não usar imagens neles.
- **Android TV:** a mesma página deve abrir pelo Google Cast, mas a documentação não garante. Testar antes de pensar em um app próprio.
- **Pacotes de extensão:** animação e som para certas bolas, como os dois patinhos do 22, ligados pelo anfitrião. Todos os aparelhos já recebem cada bola, então as regras não mudam. Falta reunir os apelidos brasileiros.
- **Tabela de números maior na TV.**
- **Foto da cartela de papel também no navegador.**
- **Remover uma pessoa da sala.**
- **Renovar a assinatura do iPhone sozinho**, antes dos 7 dias.
- **Do app de referência, "bingo!!":** gravar os números com a própria voz, mostrar só a bola ou só a tabela na TV e sorteio com o app em segundo plano.

### Pesquisado e deixado de lado

- **Convite por Bluetooth** (Eddystone, Physical Web): o Google encerrou.
- **Auracast:** é só para áudio, e o iPhone ainda não recebe.
- **Wi-Fi Aware:** ao que tudo indica, exige conta paga da Apple, e não há confirmação de que funcione entre iPhone e Android.
- **Chromecast a partir do navegador do iPhone:** o Google não oferece, então o iPhone precisa do app. No Chrome do computador e do Android seria possível.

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

- O anfitrião abre `https://ENDEREÇO/enter#?t=PASSE` no navegador, ou escaneia o QR Code desse link na página inicial do app, e os convites passam a ser `https://ENDEREÇO/enter#SALA?t=PASSE`.
- `/enter` é uma página da entrada: grava o cookie e segue para `/` com o mesmo `#`.
- O servidor só lê o `exp`, para encerrar as conexões que ainda estiverem abertas quando o passe vence. Quem confere a assinatura é a entrada.
