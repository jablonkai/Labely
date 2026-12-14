## Menus
menu-file = Arquivo
menu-edit = Editar
menu-insert = Inserir
menu-arrange = Organizar
menu-label = Etiqueta
menu-data = Dados
menu-view = Visualizar
menu-print = Imprimir
menu-language = Idioma

## Commands (cmd-<id> with dots and underscores as dashes)
cmd-doc-new = Nova etiqueta…
cmd-doc-open = Abrir…
cmd-doc-save = Salvar
cmd-doc-close = Fechar
cmd-doc-set-label = Configurações da etiqueta
cmd-doc-check = Verificar etiqueta
cmd-element-add-text = Texto
cmd-element-add-barcode = Código de barras
cmd-element-add-code2d = Código QR / 2D
cmd-element-add-image = Imagem…
cmd-element-add-pdf-page = Página de PDF…
cmd-element-add-rect = Retângulo
cmd-element-add-ellipse = Elipse
cmd-element-add-line = Linha
cmd-element-delete = Excluir
cmd-element-duplicate = Duplicar
cmd-element-reorder = Trazer para a frente
cmd-history-undo = Desfazer
cmd-history-redo = Refazer
cmd-render-preview = Visualização de impressão
cmd-print-submit = Imprimir…
cmd-data-attach-csv = Anexar CSV…
cmd-data-attach-xlsx = Anexar planilha…
cmd-data-attach-vcard = Anexar contatos (vCard)…
cmd-data-detach = Remover dados
cmd-data-set-serial = Adicionar número de série
cmd-device-scan = Procurar impressoras
cmd-selection-set = Selecionar tudo

## Actions
action-select-all = Selecionar tudo
action-zoom-in = Ampliar
action-zoom-out = Reduzir
action-zoom-fit = Ajustar à janela
action-about = Sobre o Labely
action-allow-agent-print = Permitir que agentes imprimam
action-run-check = Executar verificação
action-scan = Procurar
action-status = Status
action-connect = Conectar
action-disconnect = Desconectar
action-create = Criar
action-cancel = Cancelar
action-print = Imprimir
action-close = Fechar

## Panels
panel-layers = Camadas
panel-properties = Propriedades
panel-check = Verificação
panel-printers = Impressoras
panel-preview = Visualização de impressão
panel-data = Dados
action-insert-date = Data
action-insert-time = Hora
action-insert-serial = Número de série
action-insert-code-from-image = Código a partir de imagem…
status-no-code-found = Nenhum código de barras ou código QR foi encontrado na imagem.
props-table = Tabela
table-row = Linha
table-column = Coluna
table-insert-row = + Linha
table-delete-row = − Linha
table-insert-column = + Coluna
table-delete-column = − Coluna
table-merge-right = Mesclar à direita
table-merge-down = Mesclar para baixo
table-split = Dividir
table-bold = Negrito
cmd-element-add-table = Tabela
cmd-element-add-icon = Ícone
cmd-element-add-border = Borda
kind-table = Tabela
kind-icon = Ícone
kind-border = Borda
layer-toggle-visible = Mostrar ou ocultar
layer-toggle-lock = Bloquear ou desbloquear
layer-front = Trazer para a frente
layer-forward = Avançar
layer-backward = Recuar
layer-back = Enviar para trás

## Element kinds
kind-text = Texto
kind-barcode = Código de barras
kind-code2d = Código 2D
kind-image = Imagem
kind-rect = Retângulo
kind-ellipse = Elipse
kind-line = Linha

## Properties
props-multiple = { $count ->
    [one] { $count } elemento selecionado
    [many] { $count } elementos selecionados
   *[other] { $count } elementos selecionados
}
props-frame = Posição e tamanho
props-content = Conteúdo
props-label = Etiqueta
prop-name = Nome
prop-x-mm = X
prop-y-mm = Y
prop-width-mm = Largura
prop-height-mm = Altura
prop-rotation-deg = Rotação (°)
prop-locked = Bloqueado
prop-hidden = Oculto
prop-hide-when-empty = Ocultar se vazio
prop-hide-when-empty-hint = Fica de fora das etiquetas em que seus dados estão vazios
prop-ink = Cor da tinta
ink-black = Preto
ink-red = Vermelho
prop-flip-h = Virar horizontalmente
prop-flip-v = Virar verticalmente
prop-corner-radius-mm = Raio do canto
prop-media = Tipo de papel
prop-fit-length = Ajustar o comprimento ao conteúdo
prop-fit-length-hint = Cada etiqueta fica do comprimento do seu conteúdo
prop-fit-min = Etiqueta mais curta
prop-fit-max = Etiqueta mais longa
prop-fit-margin = Margem após o conteúdo
prop-tail = Cauda para cabo
prop-tail-hint = Ponta da etiqueta sem impressão que envolve o cabo e fica sem conteúdo
prop-tail-length = Comprimento da cauda
prop-tail-side = Lado da cauda
prop-density = Densidade
prop-printer-model = Modelo da impressora
model-none = (nenhum)

## Check and printers
check-not-run = Ainda não verificado.
check-clean = Nenhum problema encontrado.
printers-none = Nenhuma impressora ainda. Procure ou digite um endereço na caixa de diálogo de impressão.
print-printer = Impressora
print-copies = Cópias
print-density-default = 0 = padrão do modelo

## Status
status-elements = { $count ->
    [one] { $count } elemento
    [many] { $count } elementos
   *[other] { $count } elementos
}
status-saved = Salvo.
status-printed = Enviado para a impressora.
status-no-dialogs = As caixas de diálogo de arquivo não estão disponíveis aqui.
mcp-on-hint = Os agentes podem se conectar com `labely mcp`.
mcp-off = MCP desativado
mcp-failed = O servidor MCP não iniciou: { $error }

## Misc
welcome-text = Crie e imprima etiquetas. Sem conta, sem nuvem.
default-text = Texto
about-version = Versão
about-text = Livre e de código aberto (MIT OR Apache-2.0). Funciona offline.

## Data
data-none = Nenhum dado anexado. Cada linha de um arquivo CSV ou planilha é impressa como uma etiqueta.
data-records = { $count ->
    [one] { $count } registro
    [many] { $count } registros
   *[other] { $count } registros
}
data-record = Registro
action-bind = Vincular
action-bind-hint = Vincular o texto, código de barras ou código 2D selecionado a esta coluna
data-serials = Números de série
serial-start = Início
serial-step = Incremento
serial-digits = Dígitos
serial-prefix = Prefixo
serial-suffix = Sufixo
serial-kind = Formato
serial-kind-decimal = Números
serial-kind-hex-upper = Hex (A–F)
serial-kind-hex-lower = Hex (a–f)
serial-kind-alpha-upper = Letras (A–Z)
serial-kind-alpha-lower = Letras (a–z)
serial-restart = Reiniciar a cada registro
serial-restart-hint = As cópias de um registro contam a partir do valor inicial. O próximo registro começa de novo.
print-records = Registros
print-records-hint = Por exemplo 1,3,5-7. Se ficar vazio, todos os registros são impressos.
print-count = Etiquetas
print-offset = Deslocamento
print-offset-x = X
print-offset-y = Y
print-mirror = Espelhar (mídia transparente ou termocolante)
print-rotate-180 = Girar 180° (outra direção de saída)
print-grayscale = Tons de cinza
print-grayscale-hint = Imprimir fotos e sombreados em 16 níveis de cinza em vez de pontos
print-cut = Corte
print-cut-default = Padrão da impressora
print-cut-none = Sem corte
print-cut-partial = Corte parcial
print-cut-full = Corte total
print-cut-half = Meio corte
print-cut-hint = O que o cortador faz após cada etiqueta
menu-align = Alinhar
align-left = Bordas esquerdas
align-center = Centros horizontais
align-right = Bordas direitas
align-top = Bordas superiores
align-middle = Centros verticais
align-bottom = Bordas inferiores
distribute-horizontal = Distribuir horizontalmente
distribute-vertical = Distribuir verticalmente
action-snap = Encaixar nas guias
action-show-grid = Mostrar grade
prop-grid-mm = Grade (mm)
menu-label-color = Cor da etiqueta
color-white = Branco
color-yellow = Amarelo
color-pink = Rosa
color-blue = Azul
color-green = Verde
color-transparent = Transparente
cmd-element-group = Agrupar
cmd-element-ungroup = Desagrupar
cmd-element-lock = Bloquear / desbloquear

## Templates and export
cmd-template-new = Novo a partir de modelo…
cmd-template-save = Salvar como modelo…
cmd-export-png = Exportar PNG…
cmd-export-pdf = Exportar PDF…
cmd-data-attach-images = Anexar imagens…
action-save = Salvar
templates-title = Modelos
templates-search = Pesquisar
templates-starters = Modelos iniciais
templates-mine = Meus modelos
templates-new-folder = Nova pasta
templates-rename-folder = Renomear
templates-delete-folder = Excluir pasta
templates-empty = Ainda não há modelos aqui. Salve uma etiqueta com Arquivo > Salvar como modelo.
templates-pick = Escolha um modelo; um clique duplo o abre.
templates-open = Abrir
templates-duplicate = Duplicar
templates-rename = Renomear
templates-move-to = Mover para…
templates-delete = Excluir
templates-folder = Pasta
templates-exists = Já existe um modelo com este nome.
templates-replace = Substituir
status-template-saved = Salvo como modelo.
status-exported = Exportado.
template-name-badge = Crachá
template-price-tag = Etiqueta de preço
template-asset-tag = Etiqueta de patrimônio
template-address = Endereço
template-qr-link = Link em QR
template-storage-box = Caixa organizadora
template-jar = Pote
template-cable-flag = Bandeira de cabo
template-wifi = Wi-Fi
template-shipping = Envio
template-spice = Tempero
template-freezer-bag = Saco para freezer
template-leftovers = Sobras
template-meal-prep = Marmitas
template-pantry-bin = Pote da despensa
template-bake-sale = Venda de doces
template-allergens = Alérgenos
template-opened-on = Aberto em
template-recipe-qr = Receita em QR
template-file-folder = Pasta de arquivo
template-binder-spine = Lombada de fichário
template-shelf-label = Etiqueta de prateleira
template-desk-name = Nome de mesa
template-inventory-bin = Caixa de estoque
template-key-tag = Identificador de chave
template-return-to-owner = Devolver ao dono
template-cable-wrap = Etiqueta enrolada para cabo
template-patch-panel = Patch panel
template-power-adapter = Fonte de alimentação
template-network-port = Porta de rede
template-breaker-panel = Quadro de disjuntores
template-server-rack = Rack de servidores
template-charger = Carregador
template-outlet = Tomada
template-return-address = Remetente
template-contact-address = Endereço dos contatos
template-fragile = Frágil
template-this-way-up = Este lado para cima
template-keep-cold = Manter refrigerado
template-parcel-contents = Conteúdo do pacote
template-box-of = Caixa de
template-moving-box = Caixa de mudança
template-order-tracking = Rastreio do pedido
template-conference-badge = Crachá de evento
template-table-number = Número da mesa
template-place-card = Marcador de lugar
template-gift-tag = Etiqueta de presente
template-party-favor = Lembrancinha de festa
template-raffle-ticket = Bilhete de rifa
template-wedding-favor = Lembrancinha de casamento
template-coat-check = Chapelaria
template-category-kitchen = Cozinha
template-category-office = Escritório
template-category-cables = Cabos
template-category-shipping = Envio
template-category-events = Eventos
templates-category-all = Todos
templates-fits = Cabe no rolo

## Print queue and history
cmd-job-history = Histórico de impressões…
panel-jobs = Trabalhos de impressão
jobs-none = Nenhum trabalho de impressão ainda.
jobs-paused = A fila está pausada: os trabalhos na fila aguardam.
job-queued = na fila
job-printing = imprimindo
job-done = concluído
job-failed = falhou
job-cancelled = cancelado
action-pause = Pausar
action-resume = Retomar
action-clear-finished = Limpar concluídos
action-clear-history = Limpar histórico
history-title = Histórico de impressões
history-empty = Nada impresso ainda.
history-pages = { $count ->
    [one] { $count } página
    [many] { $count } páginas
   *[other] { $count } páginas
}
status-queued = Na fila para impressão.
status-job-done = Impresso: { $name }

## Label paper and printer settings
cmd-paper-list = Papel de etiqueta…
cmd-paper-detect = Detectar o papel carregado
cmd-device-calibrate = Configurações e calibração da impressora…
media-gap = Etiquetas com espaço
media-black-mark = Marca preta
media-continuous = Rolo contínuo
media-transparent = Transparente
papers-title = Papel de etiqueta
papers-search = Pesquisar
papers-fitting = Só papéis compatíveis com a impressora
papers-none = Nenhum papel encontrado.
papers-use = Usar
papers-link = Vincular
papers-link-button = Vincular a um papel…
papers-link-hint = Escolha o papel com RFID { $barcode } ou adicione-o abaixo.
papers-add = Adicionar seu próprio papel
papers-add-button = Adicionar papel
paper-loaded = Carregado: { $name } (restam { $count })
paper-mismatch = A etiqueta tem tamanho ou tipo diferente.
action-auto-apply-paper = Usar automaticamente o papel detectado
action-auto-apply-paper-hint = Quando um rolo for reconhecido, ajustar a etiqueta ao papel dele sem perguntar.
status-paper-applied = Etiqueta ajustada ao papel carregado: { $name }
paper-unknown = Papel desconhecido carregado (RFID { $barcode }, restam { $count }).
device-title = Configurações da impressora
device-auto-off = Desligar após
auto-off-1 = 15 minutos
auto-off-2 = 30 minutos
auto-off-3 = 45 minutos
auto-off-4 = 60 minutos
device-sound-power = Bipe ao ligar
device-sound-bluetooth = Bipe do Bluetooth
device-unsupported = sem suporte
device-calibrate = Calibrar papel
device-calibrate-hint = A impressora avança as etiquetas até encontrar a borda de uma. Faça isso depois de carregar um novo tipo de papel.
device-calibrate-button = Calibrar
action-printer-settings = Configurações…
status-paper-linked = Papel vinculado à tag RFID.
status-settings-saved = Configurações da impressora salvas.
status-calibrated = Calibração concluída.
status-pick-printer = Conecte uma impressora primeiro ou escolha uma no painel de impressoras.
status-no-rfid = A impressora não informa nenhum papel com RFID.
status-scanning = Procurando impressoras…
status-connecting = Conectando a { $address }…
status-reading-printer = Lendo a impressora…

## Shell (slice 3.6b)
cmd-doc-rotate-label = Girar o papel da etiqueta
menu-recent = Abrir recentes
action-clear-recent = Limpar lista
status-recent-missing = { $path } não existe mais; removido da lista de recentes.
drop-hint-image = Solte para adicionar a imagem
drop-hint-open = Solte para abrir
drop-hint-data = Solte para anexar os dados
drop-hint-unsupported = O Labely não pode usar este arquivo
status-drop-unsupported = O Labely não pode usar { $name }.
status-drop-needs-editor = Abra uma etiqueta para edição para adicionar { $name }.
close-title = Alterações não salvas
close-unsaved = Salvar as alterações em “{ $name }” antes de fechar?
action-discard = Não salvar
quit-jobs-title = Ainda há trabalhos de impressão em andamento
quit-jobs-text = Se você sair agora, os trabalhos de impressão não concluídos serão interrompidos.
action-quit = Sair mesmo assim
recover-title = Restaurar os documentos não salvos?
recover-text = O Labely não foi fechado corretamente da última vez. Estes documentos tinham alterações não salvas:
recover-restore = Restaurar
recover-discard = Descartar
status-recovery-skipped = Não foi possível ler uma cópia de recuperação, e ela foi ignorada: { $path }
app-menu-services = Serviços
app-menu-hide = Ocultar Labely
app-menu-hide-others = Ocultar outros
app-menu-show-all = Mostrar tudo
app-menu-quit = Encerrar Labely
action-copy = Copiar
action-cut = Recortar
action-paste = Colar
action-show-rulers = Réguas
menu-units = Unidades
units-mm = Milímetros
units-inch = Polegadas
settings-theme = Aparência
theme-system = Sistema
theme-light = Claro
theme-dark = Escuro

## Text and data (3.6c)
cmd-element-mirror = Cópia espelhada (esquerda–direita)
action-mirror-vertical = Cópia espelhada (cima–baixo)
props-mirror-of = Cópia espelhada do elemento { $id }
action-unlink = Desvincular
props-style-selection = Seleção
props-style-selection-hint = Selecione parte do texto acima e aplique um estilo a ela
action-clear-styles = Limpar estilos
props-crop = Cortar
crop-left = Esquerda
crop-right = Direita
crop-top = Cima
crop-bottom = Baixo
action-reset-crop = Redefinir corte
data-drag-hint = Arraste uma coluna até um elemento para vinculá-la, ou até um espaço vazio para criar um texto.
action-add-from-column = Adicionar um elemento vinculado a esta coluna
action-save-as = Salvar como…
action-add-font = Adicionar arquivo de fonte…
cmd-font-add = Adicionar arquivo de fonte
status-font-added = Fonte adicionada: { $fonts }
prop-line-style = estilo da linha
line-solid = Sólida
line-dashed = Tracejada
line-dotted = Pontilhada
table-clear = Limpar texto
table-clear-hint = Esvazia todas as células; os estilos permanecem
table-cell-align = Alinhamento da célula
table-align-default = Padrão da tabela
halign-left = Esquerda
halign-center = Centro
halign-right = Direita
halign-justify = Justificado
table-cell-size = Tamanho da fonte da célula
table-cell-invert = Branco sobre preto
table-row-height = Altura da linha
table-column-width = Largura da coluna
table-weight-hint = Em relação às outras linhas ou colunas
print-copies-column = Cópias a partir de coluna
print-copies-column-none = Igual para todos os registros
print-copies-column-hint = Uma coluna com o número de cópias de cada registro
print-preview = Visualização (como será impresso)
print-ask = Preencher antes de imprimir
print-ask-hint = Usado só nesta impressão. A etiqueta não é alterada.
# Operator screen: a document opened for printing (ADR-0058)
operator-open = Abrir para imprimir…
operator-open-file = Abrir para imprimir
operator-title = Aberta para imprimir
operator-subtitle = Preencha os campos, escolha a quantidade e imprima. A etiqueta não pode ser editada aqui.
operator-nothing = Esta etiqueta não tem nada para preencher. Escolha a quantidade e imprima.
operator-edit = Editar modelo…
operator-edit-title = Editar o modelo?
operator-edit-text = O editor abre e a etiqueta pode ser alterada. As alterações só chegam ao arquivo quando você o salva. Isso evita alterações acidentais; não é um bloqueio.
operator-edit-confirm = Editar modelo
data-sheet = Planilha
data-header-row = A primeira linha é o cabeçalho
data-header-row-hint = Desativado: a primeira linha é de dados e as colunas se chamam A, B, C…
device-battery = Bateria { $percent }%
device-lid-open = Tampa aberta
device-no-paper = Sem etiquetas
device-labels-left = Restam { $left } de { $total } etiquetas
device-firmware = Firmware { $version }
device-hardware = Hardware { $version }
device-serial = N/S { $serial }
connect-failed = Não foi possível conectar a { $address }
connect-tip-power = Verifique se a impressora está ligada; pressione o botão dela para despertá-la.
connect-tip-other-app = Feche outros apps que possam estar conectados a ela (só um pode se conectar por vez).
connect-tip-bt-permission = Permita que o Labely use o Bluetooth (macOS: Ajustes do Sistema → Privacidade e Segurança → Bluetooth).
connect-tip-distance = Aproxime a impressora do computador.
connect-tip-rescan = Procure novamente: o endereço pode mudar depois que a impressora reinicia.
connect-tip-cable = Use um cabo USB que transmita dados, não só energia.
connect-tip-port = Tente outra porta USB e procure novamente.
action-retry = Tentar novamente
status-jobs = { $count ->
    [one] { $count } trabalho de impressão
    [many] { $count } trabalhos de impressão
   *[other] { $count } trabalhos de impressão
}
panel-elements = Elementos
palette-hint = Clique para adicionar ou arraste até a etiqueta

# Redesigned shell (design/labely-desktop.figcraft)
tab-home = Início
rail-insert = Adicionar
rail-layers = Camadas
rail-data = Dados
rail-templates = Modelos
rail-settings = Configurações
inspector-element = Elemento
inspector-label = Etiqueta
toolbar-print = Imprimir
layers-search = Pesquisar camadas…
layers-hint = Clique com o botão direito para ordenar · Shift-clique para adicionar à seleção
status-selected = { $count ->
    [one] { $count } selecionado
    [many] { $count } selecionados
   *[other] { $count } selecionados
}
status-agents = Os agentes podem se conectar: { $url }
canvas-paper = Trocar o papel da etiqueta
home-greeting = Olá!
home-title = Que etiqueta vamos fazer hoje?
home-search = Pesquisar modelos e etiquetas…
home-new-title = Nova etiqueta
home-new-hint = Uma etiqueta em branco no tamanho escolhido
home-template-title = A partir de um modelo
home-template-hint = Modelos iniciais e suas próprias pastas
home-data-title = Etiquetas a partir de dados
home-data-hint = CSV ou Excel: uma etiqueta por linha
home-open-title = Abrir…
home-open-hint = Um arquivo .labely deste computador
home-quick-size = Tamanho rápido:
home-custom-size = Personalizado…
home-starters = Modelos para começar
home-own = Seus modelos
home-all = Todos
home-recent-empty = As etiquetas que você abrir ou salvar aparecem aqui.
home-agents-title = Também funciona com agentes
home-agents-text = O Claude ou outro cliente MCP pode usar os mesmos comandos por meio de `labely mcp`; você vê cada alteração ao vivo.
home-printer-none = Nenhuma impressora conectada
home-printer-connected = Conectada
home-battery = Bateria
home-paper = Papel
home-settings = Configurações
home-language = Idioma
home-history = Histórico
field-x = X
field-y = Y
field-width = L
field-height = A
field-size = Tamanho
field-radius = R
action-rotate-quarter = Girar 90°
props-text = Texto
prop-font = Fonte
prop-fit = Ajustar à caixa
fit-none = Tamanho fixo
fit-shrink = Reduzir para caber
fit-fill = Preencher a caixa
prop-bold = Negrito
prop-italic = Itálico
prop-underline = Sublinhado
layer-front-short = Para a frente
layer-forward-short = Avançar
layer-backward-short = Recuar
layer-back-short = Para trás
orientation-landscape = Paisagem
orientation-portrait = Retrato
props-grid-snap = Grade e encaixe
check-count = { $count ->
    [one] { $count } ocorrência
    [many] { $count } ocorrências
   *[other] { $count } ocorrências
}
field-rotation = Rot
field-grid = Passo
props-arrange = Ordem
print-1bit = 1 bit
print-raster-caption = Como chega ao papel: { $dpi } dpi, preto e branco
data-record-prev = Registro anterior
data-record-next = Próximo registro
print-record-of = Registro { $record } de { $count }
print-address = Endereço da impressora
print-not-connected = Não conectada; o Labely se conecta quando você imprimir
print-fewer = Menos
print-more = Mais
print-density-auto = Padrão do modelo
print-advanced = Deslocamento, espelhamento e giro
print-check-ok = Verificação: nenhum problema
print-labels = { $count ->
    [one] { $count } etiqueta
    [many] { $count } etiquetas
   *[other] { $count } etiquetas
}
print-agents-note = Os agentes só podem imprimir quando você permitir.
print-agents-allowed = Os agentes podem imprimir agora.
action-print-n = { $count ->
    [one] Imprimir { $count } etiqueta
    [many] Imprimir { $count } etiquetas
   *[other] Imprimir { $count } etiquetas
}
data-bound = Vinculado
data-columns = { $count ->
    [one] { $count } coluna
    [many] { $count } colunas
   *[other] { $count } colunas
}
data-columns-title = Colunas
data-records-title = Registros
data-print-range = Imprimir:
data-find = Localizar registro…
data-find-hint = Digite ou escaneie um valor e pressione Enter para ir até o registro.
data-find-print = Imprimir registro { $record }
templates-starters-short = Iniciais
templates-mine-short = Meus
props-barcode = Código de barras
prop-symbology = Tipo
prop-value = Valor
barcode-valid = Válido · dígito verificador: { $digit }
barcode-invalid = Comprimento ou dígito verificador incorreto
prop-readable = Texto legível
prop-text-place = Posição do texto
place-below = Abaixo
place-above = Acima
prop-text-size-pt = Tamanho do texto (pt)
prop-direction = Direção
prop-line-spacing = Espaçamento entre linhas
prop-letter-spacing-mm = Espaçamento entre letras
prop-wrap = Quebrar linhas
prop-invert = Inverter
prop-valign = Alinhamento vertical
prop-max-length-mm = Comprimento máximo
prop-stroke-mm = Espessura da linha
prop-fill = Preenchimento
prop-data = Conteúdo
prop-keep-aspect = Manter proporção
prop-brightness = Brilho
prop-contrast = Contraste
prop-dither = Pontilhamento
prop-threshold = Limiar
prop-style = Estilo
newdoc-size = Tamanho
newdoc-orientation = Orientação
newdoc-color = Cor da etiqueta
newdoc-name-hint = Sem título
newdoc-connected = { $name } conectada
newdoc-loaded = A impressora está com papel de { $width } × { $height } mm.
newdoc-use-size = Usar este tamanho
newdoc-read-paper = Ler o papel carregado
newdoc-from-template = Usar um modelo em vez disso…
export-title = Exportar
export-format = Formato
export-resolution = Resolução
export-records = Registros
export-current = Registro atual
export-all = Todos ({ $count })
export-path = Salvar em
export-path-hint = Escolha um arquivo…
export-browse = Escolher um arquivo
export-files = { $count ->
    [one] { $count } arquivo: { $first } … { $last }
    [many] { $count } arquivos: { $first } … { $last }
   *[other] { $count } arquivos: { $first } … { $last }
}
export-action = Exportar
export-sheet = Folha de etiquetas
export-sheet-sub = Várias etiquetas em uma página, para impressora de escritório
export-sheet-page = Tamanho da página
export-sheet-letter = Carta (EUA)
export-sheet-custom = Personalizado
export-sheet-page-width = Largura da página
export-sheet-page-height = Altura da página
export-sheet-rows = Linhas
export-sheet-columns = Colunas
export-sheet-auto = Automático
export-sheet-centre = Centralizar na página
export-sheet-margin-top = Margem superior
export-sheet-margin-left = Margem esquerda
export-sheet-gap-x = Espaço entre colunas
export-sheet-gap-y = Espaço entre linhas
export-sheet-start = Começar na etiqueta
export-sheet-start-sub = Pula os lugares já usados da primeira folha
export-sheet-summary = Por folha: { $columns } × { $rows }
share-link = Compartilhar como link
share-qr = Compartilhar como código QR
share-title = Compartilhar etiqueta
share-sub = O link contém a etiqueta inteira. Quem abrir no Labely recebe uma cópia.
share-copy = Copiar link
share-copied = Link copiado.
share-save-qr = Salvar código QR…
share-qr-saved = Código QR salvo.
share-no-qr = O link é longo demais para um código QR ({ $bytes } de no máximo { $limit } bytes). Compartilhe o link em vez disso.
share-too-large = A etiqueta é grande demais para um link ({ $bytes } de no máximo { $limit } bytes). As imagens a deixam grande. Compartilhe o arquivo .labely em vez disso.
share-open-link = Abrir link…
share-open-title = Abrir um link do Labely
share-open-sub = A etiqueta abre como um documento novo, não salvo.
share-open = Abrir
share-opened = Aberto a partir de um link. Salve para mantê-lo.
history-subtitle = Todas as impressões ficam neste computador; qualquer uma pode ser impressa novamente.
history-progress = { $done } / { $total } etiquetas
history-summary = { $count } impressões · { $labels } etiquetas
history-col-label = Etiqueta
history-col-time = Hora
history-col-printer = Impressora
history-col-count = Quantidade
history-col-state = Status
history-reprint = Imprimir novamente
history-continue = Continuar
templates-subtitle = Modelos iniciais e suas próprias pastas – um clique duplo abre um deles.
templates-default-folder = Padrão
templates-count = { $count ->
    [one] { $count } modelo
    [many] { $count } modelos
   *[other] { $count } modelos
}
printers-subtitle = Impressoras de etiquetas conectadas por USB ou Bluetooth.
printers-search = Procurar impressoras
printers-mine = Meus dispositivos
printers-none-connected = Nenhuma impressora conectada.
printers-connected = Conectada
printers-nearby = Por perto
printers-rescan = Procurar…
printers-manual = Digitar um endereço…
printers-manual-hint = Por exemplo usb:/dev/cu.usbmodem1 ou ble:AA:BB:CC:DD:EE:FF
printers-model-auto = Automático (NIIMBOT)
printers-model-hint = Modelo de uma impressora que não é NIIMBOT. Uma impressora USB ou de rede não informa o modelo.
printers-tip = Não encontrou? Ligue a impressora e conecte-a por USB ou permita o Bluetooth.
printers-battery = Bateria
printers-battery-note = Atualize com Status
printers-paper = Papel
printers-paper-unknown = Ainda não lido
printers-resolution = Resolução
printers-width = Área imprimível: { $mm } mm
printers-labels = Etiquetas restantes
printers-labels-of = de { $total }
printers-labels-unknown = Sem papel com RFID
printers-agents = Os agentes podem imprimir
printers-agents-hint = Os clientes MCP só podem enviar trabalhos de impressão enquanto isto estiver ativado.
printers-settings-hint = Desligamento automático, bipes e calibração do papel.
settings-subtitle = Todas as configurações ficam salvas neste computador.
settings-general = Geral
settings-appearance = Aparência
settings-editor = Editor
settings-agents = Agentes (MCP)
settings-about = Sobre
settings-language-hint = O idioma dos menus e painéis.
language-system = Idioma do sistema
settings-grid-hint = Espaçamento da grade na tela.
settings-mcp = Servidor MCP
settings-mcp-on = Em execução
settings-address = Endereço
settings-address-hint = Acessível somente deste computador.
settings-copy = Copiar
settings-roots = Pastas permitidas
settings-roots-hint = Os agentes só podem ler e gravar arquivos aqui.
settings-about-more = Sobre o Labely
settings-grid = Grade

# PDF import dialog (ADR-0053)
pdf-title = Importar página de PDF
pdf-page-of = Página { $page } de { $pages }
pdf-prev = Página anterior
pdf-next = Próxima página
pdf-crop-hint = Arraste sobre a página para selecionar a parte a importar.
pdf-selection = Seleção: { $width } × { $height } mm
pdf-import = Importar

# GS1 fields (ADR-0056)
props-gs1 = Campos GS1
gs1-add = Adicionar campo
gs1-move-up = Mover para cima
gs1-move-down = Mover para baixo
gs1-remove = Remover campo
gs1-decimals = Casas decimais
gs1-valid = Dados GS1 válidos
gs1-problem-syntax = Não são dados GS1: escreva cada AI entre parênteses, por ex. (01)
gs1-problem-unknown-ai = O AI ({ $ai }) não está na tabela; só os caracteres são verificados
gs1-problem-length = O AI ({ $ai }) precisa de { $expected } caracteres
gs1-problem-digits = O AI ({ $ai }) aceita apenas dígitos
gs1-problem-charset = O AI ({ $ai }) tem um caractere fora do conjunto GS1
gs1-problem-check-digit = AI ({ $ai }): o dígito verificador deveria ser { $expected }
gs1-problem-date = AI ({ $ai }): data inválida ({ $expected })
gs1-ai-sscc = SSCC (código seriado de unidade logística)
gs1-ai-gtin = GTIN (número global de item comercial)
gs1-ai-content = GTIN dos itens contidos
gs1-ai-batch = Número do lote
gs1-ai-prod-date = Data de produção
gs1-ai-due-date = Data de vencimento do pagamento
gs1-ai-pack-date = Data de embalagem
gs1-ai-best-before = Consumir de preferência até
gs1-ai-sell-by = Vender até
gs1-ai-expiry = Data de validade
gs1-ai-variant = Variante interna do produto
gs1-ai-serial = Número de série
gs1-ai-cpv = Variante do produto para o consumidor
gs1-ai-var-count = Quantidade variável de itens
gs1-ai-count = Quantidade de itens comerciais
gs1-ai-additional-id = Identificação adicional do produto
gs1-ai-cust-part = Código da peça do cliente
gs1-ai-secondary-serial = Número de série secundário
gs1-ai-ref-source = Referência à entidade de origem
gs1-ai-net-kg = Peso líquido (kg)
gs1-ai-length-m = Comprimento (m)
gs1-ai-width-m = Largura (m)
gs1-ai-depth-m = Profundidade (m)
gs1-ai-area-m2 = Área (m²)
gs1-ai-net-l = Volume líquido (l)
gs1-ai-net-m3 = Volume líquido (m³)
gs1-ai-net-lb = Peso líquido (lb)
gs1-ai-gross-kg = Peso bruto (kg)
gs1-ai-log-length-m = Comprimento, logística (m)
gs1-ai-log-width-m = Largura, logística (m)
gs1-ai-log-depth-m = Profundidade, logística (m)
gs1-ai-log-area-m2 = Área, logística (m²)
gs1-ai-log-l = Volume bruto (l)
gs1-ai-log-m3 = Volume bruto (m³)
gs1-ai-kg-per-m2 = Quilogramas por metro quadrado
gs1-ai-gross-lb = Peso bruto (lb)
gs1-ai-amount = Valor a pagar, moeda local
gs1-ai-amount-iso = Valor a pagar, moeda ISO
gs1-ai-price = Preço de um item de medida variável
gs1-ai-price-iso = Preço de um item de medida variável, moeda ISO
gs1-ai-order = Número do pedido do cliente
gs1-ai-ginc = Número da consignação (GINC)
gs1-ai-gsin = Número de identificação da remessa (GSIN)
gs1-ai-route = Código de rota
gs1-ai-ship-to = GLN de entrega
gs1-ai-bill-to = GLN de faturamento
gs1-ai-purchase-from = GLN do fornecedor
gs1-ai-ship-for = GLN do destinatário final
gs1-ai-location = GLN de um local físico
gs1-ai-pay-to = GLN do emissor da fatura
gs1-ai-prod-location = GLN do local de produção ou serviço
gs1-ai-party = GLN de uma parte
gs1-ai-ship-to-post = CEP de entrega
gs1-ai-ship-to-post-iso = CEP de entrega com código de país ISO
gs1-ai-origin = País de origem (código ISO)
gs1-ai-grai = Identificador de ativo retornável (GRAI)
gs1-ai-giai = Identificador de ativo individual (GIAI)
gs1-ai-prod-time = Data e hora de produção
gs1-ai-payment-ref = Referência do boleto de pagamento
gs1-ai-mutual = Informações acordadas entre parceiros comerciais
gs1-ai-internal = Informações internas da empresa
