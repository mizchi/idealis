module ActionValue {
  var x: int
  action writeNumber(n: int): bool = x' = n
  action applyWrite(write: int => bool, n: int): bool = write(n)
  action init = applyWrite(writeNumber, 2)
  action directInit = x' = 2
  action step = x' = (x + 1) % 5
  action relayStep = applyWrite(writeNumber, (x + 1) % 5)
  val safe = x >= 0 and x < 5
  val beforeThree = x != 3
}
