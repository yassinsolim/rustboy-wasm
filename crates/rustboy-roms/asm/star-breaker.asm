; STAR BREAKER - fixed shooter. Left/Right move, A fires, Start begins.

COLUMNS      equ 4
ROWS         equ 3
ALIENS       equ COLUMNS * ROWS
COLUMN_STEP  equ 24
ROW_STEP     equ 18
BOLTS        equ 3
SHOTS        equ 4
SHIP_Y       equ 108
FORMATION_MAX equ 160 - (COLUMNS - 1) * COLUMN_STEP - 16

STATE_TITLE  equ 0
STATE_PLAY   equ 1
STATE_OVER   equ 2

; Alien status: 0 gone, 1 alive, above 1 exploding (counts down).
ALIVE        equ 1
EXPLODING    equ 18

T_STAR       equ $01
T_LINE       equ $04
T_SHIP       equ $60
T_BOLT       equ $62
T_SHOT       equ $64
T_ALIEN      equ $66 ; three kinds, two frames each
T_BLAST      equ $72 ; two frames

; Shadow OAM slots
OAM_SHIP     equ wOam
OAM_BOLTS    equ wOam + 2 * 4
OAM_SHOTS    equ OAM_BOLTS + BOLTS * 4
OAM_ALIENS   equ OAM_SHOTS + SHOTS * 4

; HUD positions inside the window map
HUD          equ WINDOW_MAP + 32
HUD_SCORE    equ HUD + 6
HUD_WAVE     equ HUD + 14
HUD_SHIPS    equ HUD + 18

  rsset wGame
wState       rb 1
wShipX       rb 1
wShips       rb 1
wInvincible  rb 1
wShipBlast   rb 1
wCooldown    rb 1
wWave        rb 1 ; BCD
wLevel       rb 1 ; binary, capped
wClearTimer  rb 1
wFormX       rb 1
wFormY       rb 1
wFormStep    rb 1 ; +2 or -2
wFormTimer   rb 1
wAlive       rb 1
wShotTimer   rb 1
wScroll      rb 1
wAnimate     rb 1 ; 0 or 2, added to alien tiles
wHigh        rb 3
wAliens      rb ALIENS
wBolts       rb BOLTS * 2 ; y, x; y = 0 when free
wShots       rb SHOTS * 2

Stat:
  reti

GameVBlank:
  ld a, [wScroll]
  ldh [rSCY], a
  ret

GameInit:
  ld hl, BgTiles
  ld de, $8010
  ld bc, BgTilesEnd - BgTiles
  call Copy
  ld hl, SpriteTiles
  ld de, $8000 + T_SHIP * 16
  ld bc, SpriteTilesEnd - SpriteTiles
  call Copy
  ld a, %00011011 ; colour 0 is black: night sky
  ldh [rBGP], a
  ldh [rOBP0], a
  ld a, 7
  ldh [rWX], a
  ld a, 128
  ldh [rWY], a
  ld hl, Melody
  ld de, Bass
  ld a, 9
  call StartMusic

; --------------------------------------------------------------- title

ShowTitle:
  call ScreenOff
  call DrawStars
  ld hl, TextTitle
  ld de, BG_MAP + 4 * 32 + 4
  call Print
  ld hl, TextStart
  ld de, BG_MAP + 12 * 32 + 4
  call Print
  ld hl, TextHigh
  ld de, BG_MAP + 15 * 32 + 5
  call Print
  ld a, [wHigh]
  call .digits
  ld a, [wHigh + 1]
  call .digits
  ld a, [wHigh + 2]
  call .digits
  xor a
  ld [wScroll], a
  ld [wState], a
  call ClearOam
  ld a, %10010111 ; no window on the title screen
  ldh [hLcdc], a
  ret

; Prints the BCD digits of A at DE, LCD off.
.digits:
  ld b, a
  swap a
  and $0f
  add a, $30
  ld [de], a
  inc de
  ld a, b
  and $0f
  add a, $30
  ld [de], a
  inc de
  ret

UpdateTitle:
  ; The three kinds of alien and the player's ship pose for the camera.
  call Animate
  ld hl, OAM_ALIENS
  ld b, 52
  ld c, 32
  ld a, [wAnimate]
  add a, T_ALIEN
  ld d, a
.pose:
  ld e, 0
  call PutPair
  ld a, c
  add a, 40
  ld c, a
  ld a, d
  add a, 4
  ld d, a
  cp T_BLAST
  jr c, .pose
  ld hl, OAM_SHIP
  ld b, 76
  ld c, 72
  ld d, T_SHIP
  ld e, 0
  call PutPair

  ; Blink the prompt.
  ldh a, [hFrame]
  and $1f
  jr nz, .input
  ld hl, TextStart
  ldh a, [hFrame]
  and $20
  jr z, .blink
  ld hl, TextBlank
.blink:
  ld de, BG_MAP + 12 * 32 + 4
  call QueueText
.input:
  ldh a, [hPressed]
  and KEY_START | KEY_A
  ret z

StartGame:
  call ScreenOff
  call DrawStars
  call ClearScore
  ld hl, TextHud
  ld de, HUD
  call Print
  ld hl, WINDOW_MAP
  ld bc, 20
  ld a, T_LINE
  call Fill
  ld a, 72
  ld [wShipX], a
  ld a, 3
  ld [wShips], a
  ld a, 90
  ld [wInvincible], a
  xor a
  ld [wShipBlast], a
  ld [wWave], a
  ld [wLevel], a
  call ClearOam
  ld a, STATE_PLAY
  ld [wState], a
  call NextWave
  ld a, %11110111
  ldh [hLcdc], a
  jp ScreenOn

; ---------------------------------------------------------------- play

GameUpdate:
  ld a, [wState]
  or a
  jr z, .title
  dec a
  jr nz, UpdateOver
  call ScrollStars
  call Animate
  call MoveShip
  call Fire
  call MoveBolts
  call MoveAliens
  call MoveShots
  jp Draw
.title:
  jp UpdateTitle

UpdateOver:
  call Animate
  call MoveBolts
  call Draw
  ldh a, [hPressed]
  and KEY_START | KEY_A
  ret z
  call ShowTitle
  jp ScreenOn

ScrollStars:
  ld hl, wScroll
  dec [hl]
  ret

Animate:
  ldh a, [hFrame]
  and $10
  rrca
  rrca
  rrca
  ld [wAnimate], a
  ret

MoveShip:
  ldh a, [hKeys]
  ld b, a
  ld hl, wShipX
  bit 0, b
  jr z, .left
  ld a, [hl]
  cp 160 - 16
  jr nc, .left
  add a, 2
  ld [hl], a
.left:
  bit 1, b
  ret z
  ld a, [hl]
  or a
  ret z
  sub 2
  ld [hl], a
  ret

Fire:
  ld hl, wCooldown
  ld a, [hl]
  or a
  jr z, .ready
  dec [hl]
  ret
.ready:
  ldh a, [hKeys]
  and KEY_A
  ret z
  ld hl, wBolts
  ld b, BOLTS
.find:
  ld a, [hl]
  or a
  jr z, .launch
  inc hl
  inc hl
  dec b
  jr nz, .find
  ret
.launch:
  ld a, SHIP_Y - 8
  ld [hl+], a
  ld a, [wShipX]
  add a, 4
  ld [hl], a
  ld a, 11
  ld [wCooldown], a
  ld hl, SfxLaser
  jp PlayPulse

MoveBolts:
  ld hl, wBolts
  ld b, BOLTS
.loop:
  ld a, [hl]
  or a
  jr z, .next
  sub 4
  jr nc, .store
  xor a
.store:
  ld [hl], a
  or a
  call nz, HitAlien
.next:
  inc hl
  inc hl
  dec b
  jr nz, .loop
  ret

; Tests the bolt at HL against the formation. Keeps B and HL.
HitAlien:
  push bc
  push hl
  ld a, [hl+]
  add a, 2
  ld d, a ; bolt tip
  ld a, [hl]
  add a, 4
  ld e, a ; bolt centre
  ld a, [wFormX]
  ld c, a
  ld a, e
  sub c
  jr c, .miss
  ld b, 0 ; column
.column:
  cp 16
  jr c, .row
  sub COLUMN_STEP
  jr c, .miss
  inc b
  ld e, a
  ld a, b
  cp COLUMNS
  ld a, e
  jr c, .column
  jr .miss
.row:
  ld a, [wFormY]
  ld c, a
  ld a, d
  sub c
  jr c, .miss
  ld c, 0 ; row * COLUMNS
.find_row:
  cp 16
  jr c, .found
  sub ROW_STEP
  jr c, .miss
  ld e, a
  ld a, c
  add a, COLUMNS
  ld c, a
  cp ALIENS
  ld a, e
  jr c, .find_row
  jr .miss
.found:
  ld a, c
  add a, b
  ld e, a
  ld d, 0
  ld hl, wAliens
  add hl, de
  ld a, [hl]
  cp ALIVE
  jr nz, .miss
  ld [hl], EXPLODING
  ld hl, wAlive
  dec [hl]
  ; 30, 20 or 10 points from the top row down.
  ld a, c
  ld e, $30
  or a
  jr z, .score
  ld e, $20
  cp COLUMNS
  jr z, .score
  ld e, $10
.score:
  ld d, 0
  call AddScore
  ld de, HUD_SCORE
  call QueueScore
  ld hl, SfxBlast
  call PlayNoise
  pop hl
  ld [hl], 0
  pop bc
  ret
.miss:
  pop hl
  pop bc
  ret

MoveAliens:
  ; Explosions run their course.
  ld hl, wAliens
  ld b, ALIENS
.decay:
  ld a, [hl]
  cp ALIVE + 1
  jr c, .skip
  dec a
  cp ALIVE
  jr nz, .write
  xor a
.write:
  ld [hl], a
.skip:
  inc hl
  dec b
  jr nz, .decay

  ld a, [wAlive]
  or a
  jr nz, .march
  ld hl, wClearTimer
  dec [hl]
  ret nz
  jp NextWave

.march:
  ld hl, wFormTimer
  dec [hl]
  ret nz
  ; Fewer aliens and later waves march faster: (alive + 8 - 2 * level) / 4.
  ld a, [wLevel]
  add a, a
  ld b, a
  ld a, [wAlive]
  add a, 8
  sub b
  jr nc, .delay
  xor a
.delay:
  srl a
  srl a
  inc a
  ld [hl], a

  ld a, [wFormStep]
  ld b, a
  ld a, [wFormX]
  add a, b
  cp FORMATION_MAX + 1
  jr nc, .turn
  ld [wFormX], a
  ret
.turn:
  xor a
  sub b
  ld [wFormStep], a
  ld a, [wFormY]
  add a, 4
  ld [wFormY], a
  ; Landed? The lowest living row decides.
  ld b, a
  ld hl, wAliens + ALIENS - 1
  ld c, ALIENS
.lowest:
  ld a, [hl-]
  cp ALIVE
  jr z, .bottom
  dec c
  jr nz, .lowest
  ret
.bottom:
  ld a, c
  dec a
  ld c, 16
.add_row:
  sub COLUMNS
  jr c, .compare
  ld d, a
  ld a, c
  add a, ROW_STEP
  ld c, a
  ld a, d
  jr .add_row
.compare:
  ld a, b
  add a, c
  cp SHIP_Y
  ret c
  ld a, 8
  ld [wFormY], a
  jp LoseShip

MoveShots:
  call SpawnShot
  ld hl, wShots
  ld b, SHOTS
.loop:
  ld a, [hl]
  or a
  jr z, .next
  ; One pixel per frame, two from the third wave on.
  inc a
  ld c, a
  ld a, [wLevel]
  cp 3
  ld a, c
  jr c, .moved
  inc a
.moved:
  cp 120
  jr c, .store
  xor a
.store:
  ld [hl], a
  cp SHIP_Y - 4
  jr c, .next
  ld a, [wInvincible]
  or a
  jr nz, .next
  inc hl
  ld a, [wShipX]
  sub 6
  ld c, a
  ld a, [hl-]
  sub c ; shot x - ship x + 6
  cp 20
  jr nc, .next
  ld [hl], 0
  push bc
  push hl
  call LoseShip
  pop hl
  pop bc
.next:
  inc hl
  inc hl
  dec b
  jr nz, .loop
  ret

; Every so often a random living alien drops a shot.
SpawnShot:
  ld hl, wShotTimer
  dec [hl]
  ret nz
  ld a, [wLevel]
  add a, a
  add a, a
  ld b, a
  ld a, 52
  sub b
  ld [hl], a
  call Random
  and $0f
  cp ALIENS
  jr c, .pick
  sub ALIENS
.pick:
  ld c, a
  ld e, a
  ld d, 0
  ld hl, wAliens
  add hl, de
  ld a, [hl]
  cp ALIVE
  ret nz
  ld hl, wShots
  ld b, SHOTS
.find:
  ld a, [hl]
  or a
  jr z, .free
  inc hl
  inc hl
  dec b
  jr nz, .find
  ret
.free:
  call AlienPosition
  ld a, b
  add a, 14
  ld [hl+], a
  ld a, c
  add a, 4
  ld [hl], a
  ret

; Screen position of alien C: B = y, C = x. Keeps DE and HL.
AlienPosition:
  ld a, [wFormY]
  ld b, a
  ld a, c
.row:
  cp COLUMNS
  jr c, .column
  sub COLUMNS
  ld c, a
  ld a, b
  add a, ROW_STEP
  ld b, a
  ld a, c
  jr .row
.column:
  ld c, a
  add a, a
  add a, c
  add a, a
  add a, a
  add a, a ; column * 24
  ld c, a
  ld a, [wFormX]
  add a, c
  ld c, a
  ret

LoseShip:
  ld a, 120
  ld [wInvincible], a
  ld a, 24
  ld [wShipBlast], a
  ld hl, SfxDeath
  call PlayNoise
  ld hl, wShips
  dec [hl]
  ld a, [hl]
  push af
  add a, $30
  ld de, HUD_SHIPS
  call QueueTile
  pop af
  ret nz
  ld a, STATE_OVER
  ld [wState], a
  call KeepHighScore
  ; Line the text up with the scrolled map.
  ld a, [wScroll]
  and $f8
  ld [wScroll], a
  ld l, a
  ld h, 0
  add hl, hl
  add hl, hl ; first visible row * 32
  ld bc, 7 * 32 + 5
  add hl, bc
  ld a, h
  and $03
  or high(BG_MAP)
  ld d, a
  ld e, l
  ld hl, TextOver
  jp QueueText

KeepHighScore:
  ld hl, wScore
  ld de, wHigh
  ld b, 3
.compare:
  ld a, [de]
  cp [hl]
  jr c, .copy
  ret nz
  inc hl
  inc de
  dec b
  jr nz, .compare
  ret
.copy:
  ld hl, wScore
  ld de, wHigh
  ld bc, 3
  jp Copy

NextWave:
  ld a, [wWave]
  add a, 1
  daa
  ld [wWave], a
  ld de, HUD_WAVE
  call QueueBcd
  ld a, [wLevel]
  cp 8
  jr nc, .capped
  inc a
  ld [wLevel], a
.capped:
  ld hl, wAliens
  ld bc, ALIENS
  ld a, ALIVE
  call Fill
  ld hl, wShots
  ld bc, SHOTS * 2
  call Clear
  ld a, ALIENS
  ld [wAlive], a
  ld a, 60
  ld [wClearTimer], a
  ld [wShotTimer], a
  ld a, 30
  ld [wFormX], a
  ld a, 8
  ld [wFormY], a
  ld a, 2
  ld [wFormStep], a
  ld [wFormTimer], a
  ret

; ------------------------------------------------------------- drawing

Draw:
  ; Ship: explosion, blinking while invincible, or solid.
  ld a, [wShipX]
  ld c, a
  ld b, SHIP_Y
  ld d, T_SHIP
  ld e, 0
  ld hl, wShipBlast
  ld a, [hl]
  or a
  jr z, .alive
  dec [hl]
  ld d, T_BLAST
  cp 12
  jr nc, .ship
  ld d, T_BLAST + 2
  jr .ship
.alive:
  ld a, [wShips]
  or a
  jr z, .hide
  ld hl, wInvincible
  ld a, [hl]
  or a
  jr z, .ship
  dec [hl]
  bit 2, a
  jr z, .ship
.hide:
  ld b, 240 ; below the screen
.ship:
  ld hl, OAM_SHIP
  call PutPair

  ld de, wBolts
  ld b, BOLTS
  ld c, T_BOLT
  call DrawList
  ld de, wShots
  ld b, SHOTS
  ld c, T_SHOT
  call DrawList

  ; HL now points at OAM_ALIENS.
  ld c, 0
.alien:
  push bc
  push hl
  ld hl, wAliens
  ld b, 0
  add hl, bc
  ld e, [hl]
  pop hl
  ld d, T_ALIEN
  ld a, c
.kind:
  sub COLUMNS
  jr c, .kind_done
  inc d
  inc d
  inc d
  inc d
  jr .kind
.kind_done:
  ld a, [wAnimate]
  add a, d
  ld d, a
  call AlienPosition
  ld a, e
  cp ALIVE
  jr z, .show
  jr c, .gone
  ld d, T_BLAST
  cp 10
  jr nc, .show
  ld d, T_BLAST + 2
  jr .show
.gone:
  ld b, 240
.show:
  ld e, 0
  call PutPair
  pop bc
  inc c
  ld a, c
  cp ALIENS
  jr c, .alien
  ret

; Draws B single sprites with tile C from the y, x pairs at DE to OAM at HL.
DrawList:
  ld a, [de]
  inc de
  or a
  jr z, .hidden
  add a, 16
.hidden:
  ld [hl+], a
  ld a, [de]
  inc de
  add a, 8
  ld [hl+], a
  ld a, c
  ld [hl+], a
  xor a
  ld [hl+], a
  dec b
  jr nz, DrawList
  ret

ClearOam:
  ld hl, wOam
  ld bc, 160
  jp Clear

; Scatters stars over the whole background map. LCD off.
DrawStars:
  ld hl, BG_MAP
  ld bc, 32 * 32
.cell:
  call Random
  ld d, a
  and $0f
  jr nz, .empty
  ld a, d
  swap a
  and $03
  jr .write
.empty:
  xor a
.write:
  ld [hl+], a
  dec bc
  ld a, b
  or c
  jr nz, .cell
  ret

; ---------------------------------------------------------------- data

TextTitle:
  db "STAR BREAKER", 0
TextStart:
  db "PRESS START", 0
TextBlank:
  db "           ", 0
TextHigh:
  db "HI ", 0
TextOver:
  db "GAME OVER", 0
TextHud:
  db "SCORE 000000 W01 S3", 0

; NR10-NR14: fast downward sweep
SfxLaser:
  db $1b, $80, $a1, $00, $87
; NR41-NR44
SfxBlast:
  db $00, $d2, $53, $80
SfxDeath:
  db $00, $f5, $64, $80

Melody:
  db A3, 0, E4, 0, C4, 0, E4, A3, 0, 0, G4, 0, E4, 0, C4, 0
  db F3, 0, C4, 0, A3, 0, C4, F3, 0, 0, E4, 0, D4, 0, B3, 0
Bass:
  db A3, A3, 0, A3, A3, 0, A3, 0, A3, A3, 0, A3, A3, 0, G3, 0
  db F3, F3, 0, F3, F3, 0, F3, 0, E3, E3, 0, E3, E3, 0, Gs3, 0

BgTiles:
  ; $01 faint star
  px "........"
  px "........"
  px "....1..."
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  ; $02 star
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px ".2......"
  px "........"
  px "........"
  ; $03 bright star
  px "........"
  px "..1....."
  px ".131...."
  px "..1....."
  px "........"
  px "........"
  px "......1."
  px "........"
  ; $04 HUD rule
  px "........"
  px "........"
  px "33333333"
  px "11111111"
  px "........"
  px "........"
  px "........"
  px "........"
BgTilesEnd:

; Left halves of 16x16 objects; the right half is mirrored.
SpriteTiles:
  ; ship
  px "........"
  px ".......3"
  px ".......3"
  px "......32"
  px "......32"
  px "......32"
  px ".....322"
  px "3....321"
  px "3...3221"
  px "3..32221"
  px "3.322233"
  px "33222322"
  px "32223.32"
  px "3333..33"
  px ".2.....2"
  px ".......1"
  ; bolt (8 wide, drawn once)
  px "...33..."
  px "..3333.."
  px "..3223.."
  px "..3223.."
  px "..3223.."
  px "..2112.."
  px "...11..."
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  ; enemy shot
  px "...2...."
  px "..232..."
  px ".23332.."
  px "..232..."
  px "...2...."
  px "...1...."
  px "...1...."
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  ; crab, frame 1
  px "........"
  px "..3....."
  px "...3...."
  px "..333333"
  px ".3333333"
  px "333..333"
  px "333..333"
  px "33333333"
  px "32222222"
  px "3.333333"
  px "3.3....."
  px "...33..."
  px "........"
  px "........"
  px "........"
  px "........"
  ; crab, frame 2
  px "........"
  px "..3....."
  px "3..3...."
  px "3.333333"
  px "33333333"
  px "333..333"
  px "333..333"
  px "33333333"
  px ".2222222"
  px "..333333"
  px "..3....."
  px ".3......"
  px "........"
  px "........"
  px "........"
  px "........"
  ; squid, frame 1
  px "........"
  px "......33"
  px "....3333"
  px "...33222"
  px "..332222"
  px "..32.322"
  px "..32.322"
  px "..333333"
  px "....3.33"
  px "...3.3.."
  px "..3.3.3."
  px ".3...3.."
  px "........"
  px "........"
  px "........"
  px "........"
  ; squid, frame 2
  px "........"
  px "......33"
  px "....3333"
  px "...33222"
  px "..332222"
  px "..32.322"
  px "..32.322"
  px "..333333"
  px "....3.33"
  px "....33.."
  px "...3..3."
  px "....3..3"
  px "........"
  px "........"
  px "........"
  px "........"
  ; saucer, frame 1
  px "........"
  px "......11"
  px ".....122"
  px ".....122"
  px "...33333"
  px "..322222"
  px ".3222222"
  px "33333333"
  px ".3133133"
  px "..333333"
  px "....3..3"
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  ; saucer, frame 2
  px "........"
  px "......11"
  px ".....122"
  px ".....122"
  px "...33333"
  px "..322222"
  px ".3222222"
  px "33333333"
  px ".3313313"
  px "..333333"
  px "...3...."
  px "......3."
  px "........"
  px "........"
  px "........"
  px "........"
  ; explosion, large
  px "........"
  px "...2...3"
  px "....2..3"
  px ".2...2.."
  px "..2...33"
  px "....3322"
  px "...3.211"
  px ".33.2111"
  px ".33.2111"
  px "...3.211"
  px "....3322"
  px "..2...33"
  px ".2...2.."
  px "....2..3"
  px "...2...3"
  px "........"
  ; explosion, fading
  px ".1......"
  px "........"
  px "...1...1"
  px "........"
  px ".1...2.."
  px "....1..."
  px "..2...1."
  px "........"
  px "1......."
  px "..2...1."
  px "....1..."
  px ".1...2.."
  px "........"
  px "...1...1"
  px "........"
  px ".1......"
SpriteTilesEnd:
