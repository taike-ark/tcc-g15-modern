# 06 WMI 协议规格(硬件接口层)

> 这一层必须**逐位精确**:参数编码错一位,轻则读不到温度,重则把风扇钉死在某个转速。
> 本文所有编码规则都来自 `Backend/AWCCWmiWrapper.py` 的反汇编(证据:`../_reverse/dump/Backend.AWCCWmiWrapper.dis.txt`),并用 `Backend/AWCCThermal.py` 的调用方交叉验证过。

---

## 1. 接口定位

| 项 | 值 |
|---|---|
| WMI 命名空间 | `root\WMI` |
| 类名 | `AWCCWmiMethodFunction` |
| 实例 | 单实例,取集合第 0 个 |
| 提供者 | ACPI-WMI(由 Dell BIOS 暴露),**需要管理员权限**才可调用 |
| 方法 | `GetFanSensors(arg:uint32)`、`Thermal_Information(arg:uint32)`、`Thermal_Control(arg:uint32)` |
| 返回 | 32 位整数;`0xFFFFFFFF`/`-1` 表示「无效/不支持」 |

原版取实例的写法(`AWCCThermal.__init__` 反汇编):

```python
awccClass = wmi.WMI(namespace='root\\WMI').AWCCWmiMethodFunction   # 类
awcc      = AWCCWmiWrapper(awccClass()[0])                          # 第 0 个实例
```

任何一步抛异常 → `NoAWCCWMIClass`(“AWCC WMI class not found in the system”)或 `CannotInstAWCCWMI`(“Couldn't instantiate AWCC WMI class / Make sure you're running as Admin”)。

---

## 2. 参数编码

三个方法都只吃一个 `uint32 arg`,arg 的低 8 位是**动作选择子**,高字节是载荷:

```
 31        24 23        16 15         8 7          0
 +-----------+-----------+-----------+-----------+
 |   arg2    |   arg1    |    id     |  selector |
 +-----------+-----------+-----------+-----------+
                            数值       0x01..0x06
```

| 动作 | 方法 | arg 组成 | 备注 |
|---|---|---|---|
| 查询风扇关联传感器数 | `GetFanSensors` | `(fanId << 8) \| 0x01` | 返回 `count`;≤0 或 -1 表示该 ID 不是风扇 |
| 查询第 i 个关联传感器 | `GetFanSensors` | `(i << 16) \| (fanId << 8) \| 0x02` | 返回 `sensorId` |
| 设置风扇占空比 | `Thermal_Control` | `(speed << 16) \| (fanId << 8) \| 0x02` | `speed` 0–255,>255 截断;返回 0 = 成功 |
| 读传感器温度 | `Thermal_Information` | `(sensorId << 8) \| 0x04` | 返回 ℃ |
| 读风扇转速(RPM) | `Thermal_Information` | `(fanId << 8) \| 0x05` | 返回 RPM |
| 读风扇转速百分比 | `Thermal_Information` | `(fanId << 8) \| 0x06` | 原版实现但 UI 未用 |
| 设置热模式 | `Thermal_Control` | `(mode << 8) \| 0x01` | 返回 0 = 成功 |

所有载荷写入前都做 `& 0xFF`;原版对 `id` 的有效范围有硬校验:

| 类别 | 范围 | 越界行为 |
|---|---|---|
| 传感器 `sensorId` | 1 – 48 | 返回 `None`,不调用 |
| 风扇 `fanId` | 49 – 99 | 返回 `None`(读)/`False`(写) |

### 2.1 模式取值

> 上游仓库自带一份协议文档 [`_source/tcc-g15-master/WMI-AWCC-doc.md`](../_source/tcc-g15-master/WMI-AWCC-doc.md),是作者从 ACPI-WMI MOF 里抄下来的枚举,**比应用实际用到的部分更全**。下表合并了它和应用源代码里出现过的值。

| 模式 | 值(十进制 / hex) | 应用是否使用 | 说明 |
|---|---|---|---|
| Custom(自定义) | `0` / `0x00` | ✅ | 用户手动设定风扇占空比 |
| Quiet(静音) | `150` / `0x96` | — | 部分机型的低噪模式 |
| Balanced(均衡) | `151` / `0x97` | ✅ | 1.6.0+ 固件的「均衡」标识 |
| Performance(性能) | `152` / `0x98` | — | — |
| FullSpeed(全速) | `153` / `0x99` | — | — |
| USTT_Balanced | `160` / `0xA0` | ✅(补丁) | 部分机型 151 无效时的替代值 |
| USTT_Performance | `161` / `0xA1` | — | — |
| USTT_Cool | `162` / `0xA2` | — | — |
| USTT_Quiet | `163` / `0xA3` | — | — |
| USTT_FullSpeed | `164` / `0xA4` | — | — |
| USTT_BatterySaver | `165` / `0xA5` | — | — |
| G_Mode(G 模式) | `171` / `0xAB` | ✅ | 风扇全速 |

> 未使用的 150–165 值得单独做「未验证」标注再暴露到 UI(不同机型支持度差异大),不要默认可用。

**平衡模式兼容补丁**(原版逻辑,顺序很重要):

```
if mode == Balanced:
    if patch is None:                      # 只在第一次切 Balanced 时探测
        patch = 160 if Thermal_Control((160<<8)|1) == 0 else False
        print("Balanced mode patch: ", patch)
    if isinstance(patch, int): mode = patch
return Thermal_Control((mode<<8)|1) == 0   # ← 探测成功后这里会再写一次 160
```

> **改进点**:探测与生效可以合并——探测成功即视为已切换,不必二次写入(原版多一次硬件写)。

### 2.2 方法 ID 与其他可用方法

`WMI-AWCC-doc.md` 里给出了驱动侧的 WMI 方法表,当前应用只用了 3 个:

| WmiMethodId | 方法 | 应用使用 |
|---|---|---|
| 19 | `GetFanSensors` | ✅ |
| 20 | `Thermal_Information` | ✅ |
| 21 | `Thermal_Control` | ✅ |
| 13 | `Return_OverclockingReport` | — |
| 14 | `Set_OCUIBIOSControl` | — |
| 26 | `SystemInformation` | — |
| 28 | `PowerInformation` | — |
| 37 | `GameShiftStatus` | — |
| 35 / 36 | `ReadChassisColor` / `ReadPlatformProperties` | — |
| 其它 | GPIO / Caldera / Tobii 相关 | — |

> 这些是本方案里的「未来可探索项」(例如 `PowerInformation` 可能给到功耗/电源模式),但**都不在本文档的安全假设内**,未经真机验证前不要调用写接口。

---

## 3. 风扇与传感器发现

```
fans = []
for fanId in 49..99:
    count = call('GetFanSensors', (fanId << 8) | 1)
    if count is None or count <= 0: continue
    sensors = []
    for i in range(count):
        s = call('GetFanSensors', (i << 16) | (fanId << 8) | 2)
        if s is not None: sensors.append(s)
    fans.append((fanId, tuple(sensors)))     # 顺序 = 发现顺序
```

约定(代码事实):

- `fans[0]` 被当作 **CPU 风扇**、`fans[1]` 被当作 **GPU 风扇**(`AWCCThermal.CPUFanIdx = 0`、`GPUFanIdx = 1`);
- 风扇温度 = 该风扇关联传感器表里的**第一个**传感器温度;
- 风扇转速 = 用风扇 ID 直接读 `0x05`;
- 若某机型只暴露 1 个风扇或顺序不同,UI 必须优雅降级(不能假设一定有 2 个)。

### 3.1 风扇编号与角色:三个来源互相矛盾(必须自动映射)

| 来源 | 说法 |
|---|---|
| `AWCCThermal.py:16-17` | CPU = 发现顺序第 0 个,GPU = 第 1 个 |
| `wmi-test.py:7-8` | `CPU_FAN_ID = 0x33(51)`、`GPU_FAN_ID = 0x32(50)` 硬编码 |
| `WMI-AWCC-doc.md:39` | `FanIDOrder = { 50, 59, 51, 60 }`(C# 原版的固定顺序表) |
| 开发者提示(`wmi-test.py:5-6`) | `CPU_SENSOR_ID = 1`、`GPU_SENSOR_ID = 6` |

按发现顺序升序扫描时,先遇到的是 **50**,而 `wmi-test.py` 说 50 是 **GPU**。

**结论(真机实测,2026-12-08)**:在 Dell G15 5510 / BIOS 1.43.0 上,`fan50` 关联传感器 1(CPU,69 ℃)、
`fan51` 关联传感器 6(GPU,独显断电时读 0 ℃);与上游 `AWCCThermal.py` 的「第 0 个 = CPU」一致。
即 **50 = CPU、51 = GPU**,`wmi-test.py` 的硬编码在这台机器上是反的。提示表已按此修正,
仍保留「关联传感器证据 > 提示表,冲突则 Unknown」的判定(详见 [`13-真机探测结果.md`](13-真机探测结果.md))。

---

## 4. 返回语义与错误映射

> ⚠ **2026-12-08 真机实测修正**:本节原来把 `ReturnValue` 当成数值,在 Dell G15 5510(BIOS 1.43.0)上是**错的**。
> 真实签名是 `bool Thermal_Information(uint32 arg2, out uint32 argr)`:
> **返回值是布尔成功标志,数据在出参 `argr` 里**。详见 [`13-真机探测结果.md`](13-真机探测结果.md)。

| 出参 | 含义 | 处理 |
|---|---|---|
| `argr` = `0`(写操作) | 成功 | — |
| `argr` ≠ `0`(写操作) | 失败 | 上报失败、保留 UI 原值、写日志 |
| `argr` = `-1` / `0xFFFFFFFF`(读操作) | 该 ID 无效或不支持 | 视作 `null`,**不参与**曲线/失效保护判断 |
| `argr` = 任意 uint32(读操作) | 正常读数 | 温度/转速直接使用 |
| `ReturnValue` = `false` | 驱动拒绝了这次调用 | 同上「失败」,不要把它当数值(它是布尔) |
| 方法不存在或不可调用 | 驱动缺失/系统不支持 | 启动期报 `NoAWCCWMIClass` |

调用封装(原版 `_call`):

```python
if not (hasattr(obj, method) and callable(getattr(obj, method))): return None
val = getattr(obj, method)(arg)[0]                      # python-wmi 返回出参元组,第 0 项是第一个【出参】
if not isinstance(val, int) or val in (-1, 0xFFFFFFFF): return None   # 非整数也算无效
return val
```

> 上一版文档误判 `[0]` 是 `ReturnValue`;真机 COM 探针显示该方法的 `ReturnValue` 是 **bool**,
> 出参 `argr` 才是数值。C# 侧应**优先读 `argr`**,读不到再按名字兜底(实现见 `ComWbemSession.TryReadOutValue`)。

---

## 5. C# 侧落地指引(零第三方包)

离线环境拿不到 `System.Management` / `Microsoft.Management.Infrastructure` 包,但可以用**纯 COM + dynamic** 直连 WMI 脚本 API(系统自带 `wbemdisp`):

```csharp
// 建立连接(等价于 python wmi.WMI(namespace='root\\WMI'))
var locatorType = Type.GetTypeFromProgID("WbemScripting.SWbemLocator")!;
dynamic locator = Activator.CreateInstance(locatorType)!;
dynamic service = locator.ConnectServer(".", @"root\WMI");
service.Security_.ImpersonationLevel = 3;   // Impersonate

// 取单例:必须直接用查询结果里的对象,不要再用 service.Get(path) 取一次
dynamic set = service.ExecQuery("SELECT * FROM AWCCWmiMethodFunction");
dynamic inst = set.ItemIndex(0);

// 调用方法(真机实测:入参名 arg2、出参名 argr、返回 bool、ExecMethod_ 只接受两个参数)
dynamic inParams  = inst.Methods_.Item("Thermal_Information").InParameters.SpawnInstance_();
inParams.Properties_.Item("arg2").Value = ((uint)sensorId & 0xFF) << 8 | 0x04;
dynamic outParams = inst.ExecMethod_("Thermal_Information", inParams);
uint value = Convert.ToUInt32(outParams.Properties_.Item("argr").Value);  // 0xFFFFFFFF → -1
```

要点与真机结论:

1. **入参名**:本机是 `arg2`(不是 `Arg0`/`Argument`)。首次运行枚举 `Methods_` 的入参名并缓存;拿不到时按 `arg2/arg/Arg0/Argument` 顺序试。
2. **不能用 `service.Get(instance.Path_.Path)` 再取对象**:本机 provider 对完整路径返回「找不到」,必须用查询结果里的实例对象。
3. **`ExecMethod_` 只接受 `(方法名, inParams)` 两个参数**;传 `(path, name, in, out, flags)` 或 4 参数版本在本机都会失败。
4. `dynamic` + COM 的每次调用开销在**本机实测 10–15 ms**(不是百微秒级!):1 Hz、每次 tick 6–8 次调用 ≈ 60–120 ms,可接受,但**不能再加高频轮询**;仍应单线程串行、失败退避、连续失败进入降级态。
5. 所有调用必须跑在 **ThreadPool/后台 STA 线程**,绝不能阻塞 UI 线程。
6. `AWCCWmiMethodFunction` 的实例查询在无管理员权限时**直接拒绝访问**(不是返回空集合)——启动时先做一次权限检查并给出「以管理员身份运行」引导。

### 5.1 抽象接口(便于模拟与单测)

```csharp
public interface IAwccChannel
{
    uint? ReadRaw(string method, uint arg);          // null = -1/无效
    bool  Write(string method, uint arg);            // 0 = 成功
}
```

- 生产实现:`ComAwccChannel`(上面那段);
- 测试实现:`SimulatedAwccChannel`(可脚本化读数、注入失败),CI 里跑全部逻辑测试;
- 纯函数层:`AwccCodec`(`EncodeSensorTemp(sensorId)` 等 7 个静态方法)+ `FanDiscovery`(输入 `IAwccChannel`,输出风扇表)—— **100% 单测覆盖**,这是整个项目里最该有测试的地方。

---

## 6. 真机核对脚本(需管理员 PowerShell)

```powershell
# 1) 有没有这个类
Get-CimInstance -Namespace root\WMI -ClassName AWCCWmiMethodFunction |
    Select-Object -Property * -First 1

# 2) 方法签名(入参名 / 出参名)
$c = Get-CimClass -Namespace root\WMI -ClassName AWCCWmiMethodFunction
$c.CimClassMethods | ForEach-Object {
    $_.Name
    $_.Parameters | Format-Table Name, CimType
}

# 3) 读一个温度(传感器 1)与转速(风扇 49)
$i = Get-CimInstance -Namespace root\WMI -ClassName AWCCWmiMethodFunction | Select-Object -First 1
Invoke-CimMethod -InputObject $i -MethodName Thermal_Information -Arguments @{ arg = ((1 -shl 8) -bor 4) }
Invoke-CimMethod -InputObject $i -MethodName Thermal_Information -Arguments @{ arg = ((49 -shl 8) -bor 5) }

# 4) 枚举风扇(count > 0 的才是真风扇)
49..99 | ForEach-Object {
    $r = Invoke-CimMethod -InputObject $i -MethodName GetFanSensors -Arguments @{ arg = (($_ -shl 8) -bor 1) }
    if ($r.ReturnValue -gt 0) { "{0} -> count={1}" -f $_, $r.ReturnValue }
}
```

把 2)/3)/4) 的输出贴回来,就能确定:入参名、5510 上的风扇数量与顺序、以及「120 = 满速还是 47%」这个滑杆语义。

---

## 7. 安全约束(必须写进实现)

1. **永不**在未知 `fanId` 上写占空比;写之前必须已在发现阶段确认该风扇存在。
2. 退出、崩溃、休眠前尽量把模式恢复为 `Balanced`(原版 `onExit` 会做;新版还要加「异常退出」路径与下一次启动时的脏状态检测)。
3. 用户离开 Custom 模式时必须停止写占空比,交由固件接管,避免与 AWCC/G 键打架。
4. 占空比下发做**限流**:同一风扇最小间隔 200 ms(原版滑杆为 500 ms 去抖),连续写失败 3 次自动回退到 Balanced 并通知用户——防止把风扇写在某个危险档位上。
5. 失效保护是**最后一道保险**,任何时候都不能因为 UI 卡顿/异常而失效;它必须运行在独立于 UI 的定时器上。
