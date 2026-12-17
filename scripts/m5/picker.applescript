-- D-063: native picker ONLY. Other authoring uses ordinary webview handlers.
-- Arguments are fixed by the feature-gated native bridge, never a remote path API.
on run argv
  if (count of argv) is 1 and (item 1 of argv) is "preflight" then
    tell application "System Events"
      if UI elements enabled is false then error "accessibility-preflight-required"
      return "ready"
    end tell
  end if
  if (count of argv) is not 2 and (count of argv) is not 3 then error "invalid-picker-request"
  set targetPid to (item 1 of argv) as integer
  set inputPath to item 2 of argv
  set actionName to "file"
  if (count of argv) is 3 then set actionName to item 3 of argv
  if actionName is not "file" and actionName is not "folder" and actionName is not "cancel" then error "invalid-picker-action"
  tell application "System Events"
    if UI elements enabled is false then error "accessibility-preflight-required"
    if (count of application processes whose unix id is targetPid) is not 1 then error "owned-process-missing"
    set owned to first application process whose unix id is targetPid
    set opened to false
    repeat 100 times
      if (count of windows of owned) is greater than 0 then
        if (count of sheets of window 1 of owned) is 1 then
          set opened to true
          exit repeat
        end if
      end if
      delay 0.05
    end repeat
    if opened is false then error "native-picker-not-open"
    if (unix id of first application process whose frontmost is true) is not targetPid then error "owned-picker-lost-focus"
    if actionName is not "file" then delay 5
    if (unix id of first application process whose frontmost is true) is not targetPid then error "owned-picker-lost-focus"
    if actionName is "cancel" then
      key code 53
      return "cancelled"
    end if
    keystroke "g" using {command down, shift down}
    delay 0.2
    if (unix id of first application process whose frontmost is true) is not targetPid then error "owned-picker-lost-focus"
    keystroke inputPath
    key code 36
    delay 0.2
    if (unix id of first application process whose frontmost is true) is not targetPid then error "owned-picker-lost-focus"
    key code 36
    return "selected"
  end tell
end run
