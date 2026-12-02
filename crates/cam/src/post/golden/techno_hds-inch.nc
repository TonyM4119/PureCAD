(WARNING: PureCAD CAM is highly experimental.)
(Treat this machine code with caution. Check every toolpath)
(in a simulator, then run it first without stock, at a low)
(feed, with a hand on the emergency stop, before cutting.)
(Bracket)
(T1 6 mm flat end mill, D0.2362 in)
(T2 3 mm flat end mill, D0.1181 in)
G70
G90
G40
G80
G17
G27
M143
M49
G600
(UAO,1)
G0 Z0.5906
(Contour 1)
(Tool 1: 6 mm flat end mill)
T1 M6
G0 Z0.5906
S18000 M3
(DLY,5)
G27
G0 X0.3937 Y0
G0 Z0.1969
G1 Z-0.0787 F11.81
G3 X-0.3937 Y0 I0 J0 F39.37
G3 X0.3937 Y0 I0 J0
G1 X0.7874
G0 Z0.5906
(Drill)
M5
(Tool 2: 3 mm flat end mill)
T2 M6
G0 Z0.5906
S10000 M3
(DLY,5)
G27
(No coolant on this machine: the dust shroud is down)
G0 X0.1969 Y0.1969
G0 Z0.0787
G1 Z-0.1969 F7.87
G0 Z0.5906
M5
M48
G79 Z0
M30
%
