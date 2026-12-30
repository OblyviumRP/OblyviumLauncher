; Oblyvium installer window. Replaces the look of the Tauri NSIS wizard and keeps
; its template: a start page of ours, the normal install page restyled, and a done
; page of ours. The uninstaller has the same three steps.
;
; `installer.nsi` includes this file before its variables and page list, so the
; functions live in NSIS_HOOK_PREFINISHPAGE, which runs once all of them exist.
;
; NSIS wants uninstaller functions named `un.*`, so the shared ones are in ObShared,
; inserted twice with ${OB} as the prefix.

Var ObInteractive   ; 1 when the player clicked Instalar or Desinstalar, empty on a passive update
Var ObDpi
Var ObBackground
Var ObImage
Var ObFolder
Var ObButton
Var ObDialog
Var ObFocus
Var ObFontTitle
Var ObFontText
Var ObFontSmall
Var ObFontButton

!define MUI_CUSTOMFUNCTION_GUIINIT ObGuiInit
!define MUI_CUSTOMFUNCTION_UNGUIINIT un.ObGuiInit

; NSIS writes this text on the Cancel button again when an install stops
MiscButtonText "" "" "✕" ""

Page custom ObStart ObStartLeave

; The template has no hook to change these pages, so their macros are replaced
!macroundef MUI_PAGE_INSTFILES
!macro MUI_PAGE_INSTFILES
  !define MUI_PAGE_CUSTOMFUNCTION_SHOW ObProgressShow
  !insertmacro MUI_PAGE_INIT
  !insertmacro MUI_PAGEDECLARATION_INSTFILES
!macroend

; Without the template's "Remover dados do programa" check box: it only clears the
; WebView folder, not the launcher data, and those hold the player's worlds
!macroundef MUI_UNPAGE_CONFIRM
!macro MUI_UNPAGE_CONFIRM
  !insertmacro MUI_UNSET MUI_PAGE_CUSTOMFUNCTION_PRE
  !insertmacro MUI_UNSET MUI_PAGE_CUSTOMFUNCTION_SHOW
  !insertmacro MUI_UNSET MUI_PAGE_CUSTOMFUNCTION_LEAVE
  UninstPage custom un.ObStart un.ObStartLeave
!macroend

!macroundef MUI_UNPAGE_INSTFILES
!macro MUI_UNPAGE_INSTFILES
  !define MUI_PAGE_CUSTOMFUNCTION_SHOW un.ObProgressShow
  !insertmacro MUI_UNPAGE_INIT
  !insertmacro MUI_PAGEDECLARATION_INSTFILES
  UninstPage custom un.ObDone
!macroend

; Scales a rectangle designed at 96 DPI into $R1..$R4
!macro ObRect x y w h
  ${ScaleToDpi} ${x} $ObDpi $R1
  ${ScaleToDpi} ${y} $ObDpi $R2
  ${ScaleToDpi} ${w} $ObDpi $R3
  ${ScaleToDpi} ${h} $ObDpi $R4
!macroend

!macro ObCreate type x y w h text out
  !insertmacro ObRect ${x} ${y} ${w} ${h}
  ${NSD_Create${type}} $R1 $R2 $R3 $R4 "${text}"
  Pop ${out}
!macroend

!macro ObLabel x y w h font color text out
  !insertmacro ObCreate Label ${x} ${y} ${w} ${h} "${text}" ${out}
  SendMessage ${out} ${WM_SETFONT} ${font} 1
  SetCtlColors ${out} ${color} transparent
!macroend

!macro ObCentered y h font color text
  !insertmacro ObLabel 37 ${y} 434 ${h} ${font} ${color} "${text}" $0
  ${NSD_AddStyle} $0 ${SS_CENTER}
!macroend

!macro ObLink x y w h font color text click out
  !insertmacro ObCreate Link ${x} ${y} ${w} ${h} "${text}" ${out}
  SendMessage ${out} ${WM_SETFONT} ${font} 1
  ${NSD_AddExStyle} ${out} ${WS_EX_TRANSPARENT}
  SetCtlColors ${out} ${color} transparent
  ${NSD_OnClick} ${out} ${click}
!macroend

; The art has the button shape. The link takes the keyboard focus, and the empty
; label makes the rest of the shape clickable.
!macro ObShapeButton x textX textWidth color text click out
  !insertmacro ObLink ${textX} 293 ${textWidth} 21 $ObFontButton ${color} "${text}" ${click} ${out}
  !insertmacro ObCreate Label ${x} 282 211 42 "" $0
  SetCtlColors $0 "" transparent
  ${NSD_OnClick} $0 ${click}
!macroend

; Background art. Goes last on a page: a new control sits behind the older ones.
; Dragging it moves the window, which has no title bar.
!macro ObArt name
  !insertmacro ObCreate Bitmap 0 0 508 350 "" $ObBackground
  ${NSD_AddStyle} $ObBackground ${SS_NOTIFY}
  ${NSD_OnClick} $ObBackground ${OB}ObDrag
  StrCpy $R6 "$PLUGINSDIR\${name}.jpg"
  Call ${OB}ObSetArt
!macroend

!macro ObPage
  nsDialogs::Create 1018
  Pop $ObDialog
  SetCtlColors $ObDialog ECECF5 07060D
!macroend

; Goes after the art and the last control
!macro ObShowPage
  StrCpy $ObFocus 0
  ${NSD_CreateTimer} ${OB}ObFocusTick 100
  ${NSD_SetFocus} $ObButton
  nsDialogs::Show
!macroend

; Sets the error flag when the launcher is open: Windows refuses to write to it
!macro ObCheckOpen
  ClearErrors
  ${If} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
    FileOpen $0 "$INSTDIR\${MAINBINARYNAME}.exe" a
    FileClose $0
  ${EndIf}
!macroend

; Closes an open launcher before leaving the page, so the player can refuse or try
; again there. The passive flag then skips the wizard pages.
!macro ObConfirmClose
  !insertmacro ObCheckOpen
  ${If} ${Errors}
    MessageBox MB_ICONEXCLAMATION|MB_OKCANCEL "O launcher está aberto. Clique em OK para fechar o launcher e continuar." IDOK +2
    Abort
    !insertmacro RestartManager_StartSession $RestartManagerSession
    !insertmacro RestartManager_RegisterFile $RestartManagerSession "$INSTDIR\${MAINBINARYNAME}.exe"
    System::Call 'RSTRTMGR::RmShutdown(p $RestartManagerSession, i ${RmForceShutdown}, p 0)'
    !insertmacro RestartManager_EndSession $RestartManagerSession
    !insertmacro ObCheckOpen
    ${If} ${Errors}
      MessageBox MB_ICONEXCLAMATION "Não foi possível fechar o launcher. Feche o launcher e tente de novo."
      Abort
    ${EndIf}
  ${EndIf}
  StrCpy $ObInteractive 1
  StrCpy $PassiveMode 1
!macroend

; Same as ObLabel for the install page, which is not an nsDialogs page
!macro ObInstallLabel y h font color text
  !insertmacro ObRect 37 ${y} 434 ${h}
  System::Call 'user32::CreateWindowEx(i ${WS_EX_TRANSPARENT}, t "STATIC", t "${text}", i ${WS_CHILD}|${WS_VISIBLE}|${WS_CLIPSIBLINGS}|${SS_CENTER}, i R1, i R2, i R3, i R4, p $mui.InstFilesPage, p 0, p 0, p 0) p .r0'
  SendMessage $0 ${WM_SETFONT} ${font} 1
  SetCtlColors $0 ${color} transparent
!macroend

!macro ObFile name
  File "/oname=$PLUGINSDIR\${name}.jpg" "${TAURIDIR}\nsis\${name}.jpg"
!macroend

!macro ObShared
  Function ${OB}ObGuiInit
    InitPluginsDir
    !insertmacro ObFile progress
    !if "${OB}" == ""
      !insertmacro ObFile start
      !insertmacro ObFile done
    !else
      !insertmacro ObFile uninstall
      !insertmacro ObFile removed
    !endif

    System::Call 'user32::GetDpiForWindow(p $HWNDPARENT) i .r0'
    StrCpy $ObDpi $0
    ${IfThen} $ObDpi < 96 ${|} StrCpy $ObDpi 96 ${|}
    CreateFont $ObFontTitle "Segoe UI" 16 600
    CreateFont $ObFontText "Segoe UI" 10 400
    CreateFont $ObFontSmall "Segoe UI" 9 400
    CreateFont $ObFontButton "Segoe UI" 10 600

    ; Everything the wizard draws around the page. It shows its three buttons again
    ; on every page, so those lose their size instead. Enter still triggers Next.
    ${ForEach} $1 1 3 + 1
      GetDlgItem $0 $HWNDPARENT $1
      System::Call 'user32::MoveWindow(p r0, i 0, i 0, i 0, i 0, i 0)'
      ${NSD_RemoveStyle} $0 ${WS_TABSTOP}
    ${Next}
    ${ForEach} $1 1028 1046 + 1
      GetDlgItem $0 $HWNDPARENT $1
      ShowWindow $0 ${SW_HIDE}
    ${Next}
    GetDlgItem $0 $HWNDPARENT 1256
    ShowWindow $0 ${SW_HIDE}

    ; No title bar, round corners (attribute 33, Windows 11), 508x350 in the center
    ; and the page filling it
    ${NSD_RemoveStyle} $HWNDPARENT 0xC40000 ; WS_CAPTION | WS_THICKFRAME
    ${NSD_RemoveExStyle} $HWNDPARENT 0x20301 ; the borders of a dialog
    SetCtlColors $HWNDPARENT ECECF5 07060D
    System::Call 'dwmapi::DwmSetWindowAttribute(p $HWNDPARENT, i 33, *i 2, i 4)'
    !insertmacro ObRect 0 0 508 350
    GetDlgItem $0 $HWNDPARENT 1018
    System::Call 'user32::MoveWindow(p r0, i 0, i 0, i R3, i R4, i 0)'
    System::Call 'user32::GetSystemMetrics(i 0) i .r1'
    System::Call 'user32::GetSystemMetrics(i 1) i .r2'
    IntOp $1 $1 - $R3
    IntOp $1 $1 / 2
    IntOp $2 $2 - $R4
    IntOp $2 $2 / 2
    System::Call 'user32::SetWindowPos(p $HWNDPARENT, p 0, i r1, i r2, i R3, i R4, i 0x24)'
  FunctionEnd

  ; Draws the JPEG in $R6 on $ObBackground at $R3 x $R4. NSIS alone only reads BMP
  ; and scales it badly, GDI+ comes with Windows. A failure leaves the dark color.
  Function ${OB}ObSetArt
    ${NSD_FreeImage} $ObImage
    System::Call '*(i 1, p 0, i 0, i 0) p .r1'
    System::Call 'gdiplus::GdiplusStartup(*p .r2, p r1, p 0)'
    System::Free $1
    System::Call 'gdiplus::GdipLoadImageFromFile(w R6, *p .r3)'
    System::Call 'gdiplus::GdipCreateBitmapFromScan0(i R3, i R4, i 0, i 0x26200A, p 0, *p .r4)'
    System::Call 'gdiplus::GdipGetImageGraphicsContext(p r4, *p .r5)'
    System::Call 'gdiplus::GdipSetInterpolationMode(p r5, i 7)'
    System::Call 'gdiplus::GdipDrawImageRectI(p r5, p r3, i 0, i 0, i R3, i R4)'
    System::Call 'gdiplus::GdipCreateHBITMAPFromBitmap(p r4, *p .r6, i 0xFF07060D)'
    StrCpy $ObImage $6
    System::Call 'gdiplus::GdipDeleteGraphics(p r5)'
    System::Call 'gdiplus::GdipDisposeImage(p r4)'
    System::Call 'gdiplus::GdipDisposeImage(p r3)'
    System::Call 'gdiplus::GdiplusShutdown(p r2)'
    SendMessage $ObBackground ${STM_SETIMAGE} ${IMAGE_BITMAP} $ObImage
    ; The new image paints over the transparent labels, so everything paints again
    System::Call 'user32::GetParent(p $ObBackground) p .r1'
    System::Call 'user32::RedrawWindow(p r1, p 0, p 0, i 0x85)'
  FunctionEnd

  Function ${OB}ObNext
    Pop $0
    SendMessage $HWNDPARENT ${WM_COMMAND} 1 0
  FunctionEnd

  Function ${OB}ObClose
    Pop $0
    SendMessage $HWNDPARENT ${WM_CLOSE} 0 0
  FunctionEnd

  Function ${OB}ObDrag
    Pop $0
    System::Call 'user32::ReleaseCapture()'
    SendMessage $HWNDPARENT 0xA1 2 0 ; WM_NCLBUTTONDOWN on HTCAPTION
  FunctionEnd

  ; Links do not erase their focus outline over the art, so a focus change paints all
  Function ${OB}ObFocusTick
    System::Call 'user32::GetFocus() p .r0'
    ${If} $0 <> $ObFocus
      StrCpy $ObFocus $0
      System::Call 'user32::RedrawWindow(p $ObDialog, p 0, p 0, i 0x85)'
    ${EndIf}
  FunctionEnd

  Function ${OB}ObProgressShow
    !if "${OB}" == ""
      ${If} $ObInteractive = 1
        StrCpy $UpdateMode 0
        StrCpy $R5 "Instalando o Oblyvium"
      ${Else}
        StrCpy $R5 "Atualizando o Oblyvium"
      ${EndIf}
    !else
      StrCpy $R5 "Desinstalando o Oblyvium"
    !endif

    ShowWindow $mui.InstFilesPage.ShowLogButton ${SW_HIDE}
    ShowWindow $mui.InstFilesPage.Log ${SW_HIDE}
    SetCtlColors $mui.InstFilesPage ECECF5 07060D
    !insertmacro ObRect 0 0 508 350
    System::Call 'user32::MoveWindow(p $mui.InstFilesPage, i 0, i 0, i R3, i R4, i 0)'

    ; Empty while all goes well, see ObQuiet
    !insertmacro ObRect 37 250 434 60
    StrCpy $0 $mui.InstFilesPage.Text
    System::Call 'user32::MoveWindow(p r0, i R1, i R2, i R3, i R4, i 0)'
    SendMessage $0 ${WM_SETFONT} $ObFontText 1
    ${NSD_RemoveStyle} $0 0xC ; SS_LEFTNOWORDWRAP
    ${NSD_AddStyle} $0 ${SS_CENTER}
    SetCtlColors $0 ECECF5 07060D
    ${NSD_SetText} $0 ""

    ; The wizard's own Cancel button as the X of this page: NSIS keeps it disabled
    ; while it installs and enables it when the install stops
    !insertmacro ObRect 470 10 28 26
    GetDlgItem $0 $HWNDPARENT 2
    ${NSD_SetText} $0 "✕"
    SendMessage $0 ${WM_SETFONT} $ObFontText 1
    SetCtlColors $0 "" 07060D
    System::Call 'uxtheme::SetWindowTheme(p r0, w "DarkMode_Explorer", p 0)'
    System::Call 'user32::SetWindowPos(p r0, p 0, i R1, i R2, i R3, i R4, i 0x40)'

    ; Progress bars only take colors without the theme
    !insertmacro ObRect 37 230 434 6
    StrCpy $0 $mui.InstFilesPage.ProgressBar
    System::Call 'uxtheme::SetWindowTheme(p r0, w "", w "")'
    ${NSD_RemoveExStyle} $0 0x20200 ; WS_EX_CLIENTEDGE | WS_EX_STATICEDGE
    ${NSD_RemoveStyle} $0 ${WS_BORDER}
    System::Call 'user32::SetWindowPos(p r0, p 0, i R1, i R2, i R3, i R4, i 0x34)'
    SendMessage $0 0x409 0 0xF65C8B  ; PBM_SETBARCOLOR, BGR of #8B5CF6
    SendMessage $0 0x2001 0 0x40272C ; PBM_SETBKCOLOR, BGR of #2C2740

    !insertmacro ObInstallLabel 124 32 $ObFontTitle FFFFFF "$R5"
    !insertmacro ObInstallLabel 162 20 $ObFontText A9A4BC "Versão ${VERSION} · ${MANUFACTURER}"

    !insertmacro ObRect 0 0 508 350
    System::Call 'user32::CreateWindowEx(i 0, t "STATIC", t "", i ${WS_CHILD}|${WS_VISIBLE}|${WS_CLIPSIBLINGS}|${SS_BITMAP}, i 0, i 0, i R3, i R4, p $mui.InstFilesPage, p 0, p 0, p 0) p .r0'
    StrCpy $ObBackground $0
    StrCpy $R6 "$PLUGINSDIR\progress.jpg"
    Call ${OB}ObSetArt
    ; Paints now: the copy keeps the window too busy to paint, and it would stay white
    ShowWindow $mui.InstFilesPage ${SW_SHOW}
    System::Call 'user32::RedrawWindow(p $mui.InstFilesPage, p 0, p 0, i 0x185)'
  FunctionEnd
!macroend

!macro NSIS_HOOK_PREFINISHPAGE
  Page custom ObDone ObDoneLeave

  !define OB "un."
  !insertmacro ObShared
  Function un.ObStart
    Call un.SkipIfPassive
    !insertmacro ObPage
    !insertmacro ObCentered 124 32 $ObFontTitle FFFFFF "Desinstalar o Oblyvium"
    !insertmacro ObCentered 162 42 $ObFontText A9A4BC "Só o launcher sai do computador. Seus mundos,$\ncapturas e configurações continuam guardados."
    !insertmacro ObShapeButton 260 329 110 FFFFFF "Desinstalar" un.ObNext $ObButton
    !insertmacro ObShapeButton 37 114 90 C9C5D6 "Cancelar" un.ObClose $1
    !insertmacro ObLink 478 12 20 22 $ObFontText C9C5D6 "✕" un.ObClose $1
    !insertmacro ObArt uninstall
    !insertmacro ObShowPage
  FunctionEnd

  Function un.ObStartLeave
    !insertmacro ObConfirmClose
  FunctionEnd

  Function un.ObDone
    ${IfThen} $ObInteractive <> 1 ${|} Abort ${|}
    GetDlgItem $0 $HWNDPARENT 2
    System::Call 'user32::MoveWindow(p r0, i 0, i 0, i 0, i 0, i 0)'
    !insertmacro ObPage
    !insertmacro ObCentered 124 32 $ObFontTitle FFFFFF "Oblyvium desinstalado"
    !insertmacro ObCentered 162 42 $ObFontText A9A4BC "O launcher foi removido deste computador."
    !insertmacro ObShapeButton 149 230 60 FFFFFF "Fechar" un.ObNext $ObButton
    !insertmacro ObArt removed
    !insertmacro ObShowPage
  FunctionEnd
  !undef OB

  !define OB ""
  !insertmacro ObShared
  Function ObPickFolder
    Pop $0
    nsDialogs::SelectFolderDialog "Onde instalar o Oblyvium?" "$INSTDIR"
    Pop $0
    ${If} $0 != error
      ; Always a folder of our own, even when the player picks a shared one
      ${GetFileName} "$0" $1
      ${If} $1 != "${PRODUCTNAME}"
        StrCpy $0 "$0\${PRODUCTNAME}"
      ${EndIf}
      StrCpy $INSTDIR $0
      ${NSD_SetText} $ObFolder $INSTDIR
    ${EndIf}
  FunctionEnd

  Function ObStart
    Call SkipIfPassive
    Call GetPreviousInstallLocation
    ${If} $PreviousInstallDir != ""
      StrCpy $INSTDIR $PreviousInstallDir
    ${EndIf}
    !insertmacro ObPage

    !insertmacro ObCentered 124 32 $ObFontTitle FFFFFF "Instalar o Oblyvium"
    !insertmacro ObCentered 162 20 $ObFontText A9A4BC "Versão ${VERSION} · ${MANUFACTURER}"

    !insertmacro ObLabel 53 213 300 16 $ObFontSmall A9A4BC "Pasta" $0
    !insertmacro ObLabel 53 230 335 20 $ObFontText ECECF5 "$INSTDIR" $ObFolder
    ${NSD_AddStyle} $ObFolder 0x8000 ; SS_PATHELLIPSIS
    ${If} $PreviousInstallDir == ""
      !insertmacro ObLink 410 222 50 20 $ObFontText C4B5FD "Alterar" ObPickFolder $0
    ${EndIf}

    !insertmacro ObShapeButton 260 340 90 FFFFFF "Instalar" ObNext $ObButton
    !insertmacro ObShapeButton 37 114 90 C9C5D6 "Cancelar" ObClose $1
    !insertmacro ObLink 478 12 20 22 $ObFontText C9C5D6 "✕" ObClose $1
    !insertmacro ObArt start
    !insertmacro ObShowPage
  FunctionEnd

  Function ObStartLeave
    ClearErrors
    CreateDirectory "$INSTDIR"
    ${If} ${Errors}
      MessageBox MB_ICONEXCLAMATION "Não dá para instalar nesta pasta. Escolha outra."
      Abort
    ${EndIf}
    !insertmacro ObConfirmClose
    ; Installs over an older version without uninstalling it. ObProgressShow clears it
    ; before the install runs, so the shortcuts are created.
    StrCpy $UpdateMode 1
  FunctionEnd

  Function ObDone
    ${IfThen} $ObInteractive <> 1 ${|} Abort ${|}
    GetDlgItem $0 $HWNDPARENT 2
    System::Call 'user32::MoveWindow(p r0, i 0, i 0, i 0, i 0, i 0)'
    !insertmacro ObPage
    !insertmacro ObCentered 124 32 $ObFontTitle FFFFFF "Oblyvium instalado"
    !insertmacro ObCentered 162 42 $ObFontText A9A4BC "Tudo pronto. Um atalho foi criado na Área de Trabalho$\ne no Menu Iniciar."
    !insertmacro ObShapeButton 260 310 130 FFFFFF "Abrir o Oblyvium" ObNext $ObButton
    !insertmacro ObShapeButton 37 121 80 C9C5D6 "Fechar" ObClose $1
    !insertmacro ObLink 478 12 20 22 $ObFontText C9C5D6 "✕" ObClose $1
    !insertmacro ObArt done
    !insertmacro ObShowPage
  FunctionEnd

  Function ObDoneLeave
    Call RunMainBinary
  FunctionEnd
!macroend

; Checks first, so the reason of a launcher that does not close still shows under the
; bar. After that the file names NSIS writes there would only confuse the player.
!macro ObQuiet
  !insertmacro CheckIfAppIsRunning "$INSTDIR\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
  DetailPrint ""
  SetDetailsPrint listonly
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro ObQuiet
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro ObQuiet
!macroend
